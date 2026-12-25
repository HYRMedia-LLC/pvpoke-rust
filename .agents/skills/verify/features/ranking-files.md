# Read the ranking files

Find the ranking and override files of a cup in PvPoke's data directory and read their rows.

## Sub-features

- `files-path` gives the path of a ranking or override file.
- `files-rows` reads the rows of a ranking file.
- `files-trim` gives a smaller ranking file with only the fields that a ranking run reads.
- `files-alias` gives the cup whose rankings another cup uses, and the ID of a species without its Shadow part.

## How to get to it (user POV)

- Call `gamemaster::ranking_path` or `gamemaster::override_path` with a value of `LEAGUES` and `RANKING_CATEGORIES`.
- Give the bytes of the file to `ranker::ranking_rows`. The library does not open files.
- Give the bytes of the file to `gamemaster::trim_rankings`. Read the result with `gamemaster::rankings`.
- Call `Cup::ranking_cup` and `gamemaster::base_id`.

## Driving it with drive-api.sh

Preconditions: GitHub is reachable. This repository has no ranking files, so the driver gets them from PvPoke at the
commit in `data/SOURCE.json`.

- **Read all files.** Run `.agents/skills/verify/drive-api.sh`. `shared.txt` shows the numbers of ranking files read and
  override files found. The program stops if a file in the directory has no path from the library, or if it has no rows.
- **Trim all files.** `shared.txt` shows the number of bytes of all ranking files before and after the trim. The program
  stops if a trimmed file does not read as the entries of the full file after `RankingEntry::trim`, or if a file without
  a score gives no error.
- **Print rows.** `shared.txt` shows the first three rows of `rankings/all/overall/rankings-1500.json` with their
  matchups, moveset, scores and stats.
- **Read an alias.** `shared.txt` shows that `championshipseries` reads the rankings of `all`, and that `fantasy` reads
  its own.

## Gotchas

- Some old overall files, for example `classic`, have no `stats`. Their rows have `stats: None`.
- PvPoke keeps the rankings of some cups that are not in the game master, for example `remix`. The driver reads these
  files but cannot rank the cup.
