#![warn(clippy::pedantic)]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use futures::stream::{self, StreamExt};
use indicatif::{ProgressBar, ProgressStyle};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::fs::{File, create_dir_all, rename, try_exists, write};
use tokio::io::AsyncWriteExt;

const SOUNDS_URL: &str = "https://cdn.rockwell.ventures/documents/pzizz/sounds.json";
const STORIES_URL: &str = "https://cdn.rockwell.ventures/documents/pzizz/stories.json";

#[derive(Parser)]
#[command(about = "Creates an offline backup of the audio files used by Pzizz")]
struct Args {
    #[arg(help = "Directory the CDN layout is mirrored into")]
    path: PathBuf,

    #[arg(
        short,
        long,
        default_value_t = 16,
        value_parser = clap::value_parser!(u16).range(1..),
        help = "Maximum number of simultaneous downloads",
    )]
    concurrency: u16,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<ExitCode> {
    let args = Args::parse();
    let client = Client::new();

    let sounds: Vec<Sound> = fetch_manifest(&client, SOUNDS_URL, &args.path).await?;
    let stories: Vec<Story> = fetch_manifest(&client, STORIES_URL, &args.path).await?;

    let mut urls = Vec::new();

    for sound in sounds {
        urls.push(sound.icon);
        urls.extend(sound.variations.into_iter().map(|variation| variation.url));
    }

    for story in stories {
        urls.push(story.icon);

        for narrator in story.variations {
            urls.extend(narrator.url);

            for part in narrator.variations.into_iter().flatten() {
                urls.extend(part.variations.into_iter().map(|variation| variation.url));
            }
        }
    }

    let jobs = urls
        .into_iter()
        .map(|url| Job::new(&args.path, &url))
        .collect::<Result<Vec<_>>>()?;

    let progress = ProgressBar::new(u64::try_from(jobs.len())?);
    progress.set_style(
        ProgressStyle::with_template(
            "[{elapsed_precise}] [{bar:40}] {pos}/{len} files, eta {eta}",
        )?
        .progress_chars("=> "),
    );

    let failures = stream::iter(jobs)
        .map(|job| {
            let client = &client;
            let progress = &progress;

            async move {
                let result = download(client, &job).await;
                progress.inc(1);
                result.err().map(|error| (job.url, error))
            }
        })
        .buffer_unordered(args.concurrency.into())
        .filter_map(|failure| async move { failure })
        .collect::<Vec<_>>()
        .await;

    progress.finish();

    if failures.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }

    for (url, error) in &failures {
        eprintln!("{url}: {error:#}");
    }
    eprintln!("{} file(s) failed, re-run to retry them", failures.len());

    Ok(ExitCode::FAILURE)
}

async fn fetch_manifest<T: DeserializeOwned>(client: &Client, url: &str, root: &Path) -> Result<T> {
    let job = Job::new(root, url)?;

    let body = client
        .get(job.url.clone())
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("fetching {}", job.url))?
        .text()
        .await
        .with_context(|| format!("reading {}", job.url))?;

    let parent = parent_of(&job.path)?;
    create_dir_all(parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;
    write(&job.path, &body)
        .await
        .with_context(|| format!("writing {}", job.path.display()))?;

    serde_json::from_str(&body).with_context(|| format!("parsing {}", job.url))
}

async fn download(client: &Client, job: &Job) -> Result<()> {
    if try_exists(&job.path).await? {
        return Ok(());
    }

    let parent = parent_of(&job.path)?;
    create_dir_all(parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;

    let mut response = client
        .get(job.url.clone())
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("fetching {}", job.url))?;

    let partial = partial_path(&job.path);
    let mut file = File::create(&partial)
        .await
        .with_context(|| format!("creating {}", partial.display()))?;

    while let Some(chunk) = response
        .chunk()
        .await
        .with_context(|| format!("streaming {}", job.url))?
    {
        file.write_all(&chunk)
            .await
            .with_context(|| format!("writing {}", partial.display()))?;
    }

    file.flush().await?;
    drop(file);

    rename(&partial, &job.path)
        .await
        .with_context(|| format!("finalizing {}", job.path.display()))
}

struct Job {
    url: Url,
    path: PathBuf,
}

impl Job {
    fn new(root: &Path, url: &str) -> Result<Self> {
        let url = Url::parse(url).with_context(|| format!("invalid url {url}"))?;

        let segments = url
            .path_segments()
            .with_context(|| format!("{url} has no path to mirror"))?;

        let mut path = root.to_path_buf();

        for segment in segments {
            if segment.is_empty() || segment == "." || segment == ".." {
                bail!("{url} would escape {}", root.display());
            }
            path.push(segment);
        }

        if path == root {
            bail!("{url} has no file name");
        }

        Ok(Self { url, path })
    }
}

fn parent_of(path: &Path) -> Result<&Path> {
    path.parent()
        .with_context(|| format!("{} has no parent directory", path.display()))
}

fn partial_path(path: &Path) -> PathBuf {
    let mut partial = OsString::from(path);
    partial.push(".part");
    PathBuf::from(partial)
}

#[derive(Deserialize)]
struct Sound {
    icon: String,
    variations: Vec<Variation>,
}

#[derive(Deserialize)]
struct Variation {
    url: String,
}

#[derive(Deserialize)]
struct Story {
    icon: String,
    variations: Vec<Narrator>,
}

#[derive(Deserialize)]
struct Narrator {
    variations: Option<Vec<Part>>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Part {
    variations: Vec<Variation>,
}
