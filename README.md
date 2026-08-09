# Description
Creates an offline backup of the audio files used by [Pzizz](https://pzizz.com/)

# Installation
```
cargo install pzizz-backup
```

# Usage
```
pzizz-backup <target-folder>
```

Files are mirrored into `<target-folder>` following the layout of the CDN they
come from, for example `<target-folder>/audio/sounds/ocean_loop.m4a`. The full
backup is roughly 3800 files.

Downloads that already exist are skipped, so an interrupted run can be resumed
by invoking the same command again. If any file fails, the remaining ones are
still downloaded, the failures are listed on stderr and the exit status is
non-zero.

```
pzizz-backup <target-folder> --concurrency 32
```

`--concurrency` caps how many downloads run at once and defaults to 16.
