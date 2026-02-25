use std::path::{Path, PathBuf};

use clap::Parser;
use futures::future::join_all;
use indicatif::ProgressBar;
use reqwest::Client;
use serde::Deserialize;
use serde_json::from_str;
use tokio::fs::{read_to_string, write};

#[derive(Parser)]
struct Args {
    path: PathBuf,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let mut path = args.path;

    let client = Client::new();
    let pb = ProgressBar::new(0);

    path.push("sounds.json");
    pb.inc_length(1);
    download_file(
        &client,
        "https://cdn.rockwell.ventures/documents/pzizz/sounds.json",
        &path,
        &pb,
    )
    .await;
    let sounds_text = read_to_string(&path).await.unwrap();
    let sounds_json: Vec<Sound> = from_str(&sounds_text).unwrap();
    path.pop();

    path.push("stories.json");
    pb.inc_length(1);
    download_file(
        &client,
        "https://cdn.rockwell.ventures/documents/pzizz/stories.json",
        &path,
        &pb,
    )
    .await;
    let stories_text = read_to_string(&path).await.unwrap();
    let stories_json: Vec<Story> = from_str(&stories_text).unwrap();
    path.pop();

    let mut join_handles = vec![];

    for sound in sounds_json {
        path.push(sound.icon.split("/").last().unwrap());
        pb.inc_length(1);
        join_handles.push(download_file(&client, sound.icon, path.clone(), &pb));
        path.pop();

        for variation in sound.variations {
            path.push(variation.url.split("/").last().unwrap());
            pb.inc_length(1);
            join_handles.push(download_file(&client, variation.url, path.clone(), &pb));
            path.pop();
        }
    }

    for story in stories_json {
        path.push(story.icon.split("/").last().unwrap());
        pb.inc_length(1);
        join_handles.push(download_file(&client, story.icon, path.clone(), &pb));
        path.pop();

        for narrator in story.variations {
            if let Some(url) = narrator.url {
                path.push(url.split("/").last().unwrap());
                pb.inc_length(1);
                join_handles.push(download_file(&client, url, path.clone(), &pb));
                path.pop();
            }

            if let Some(variations) = narrator.variations {
                for part in variations {
                    for variation in part.variations {
                        path.push(variation.url.split("/").last().unwrap());
                        pb.inc_length(1);
                        join_handles.push(download_file(&client, variation.url, path.clone(), &pb));
                        path.pop();
                    }
                }
            }
        }
    }

    join_all(join_handles).await;
}

async fn download_file(
    client: &Client,
    url: impl AsRef<str>,
    path: impl AsRef<Path>,
    pb: &ProgressBar,
) {
    write(
        path,
        client
            .get(url.as_ref())
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap(),
    )
    .await
    .unwrap();
    pb.inc(1);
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
