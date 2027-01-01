# History

**English** · [한국어](HISTORY.ko.md)

## GitHub repository

The public repository follows the EmotionQ Labs Git flow policy. The default branch is `develop`. Both
`main` and `develop` require pull requests, up-to-date branches, passing Linux, macOS and Windows tests, and the
`branch-policy` check. GitHub accepts merge commits for pull requests.

## Tried against the real API

Nothing yet. All operations are covered by the fake-server tests and `scripts/check_spec.py` only.

## Design notes

- **Submitting.** The record (key, path, body) is written first. Timeouts and 5xx are retried with the same key and
  bytes; 429 waits for `Retry-After`. If it still fails, the record stays `submitting` and `jobs wait` sends it again. LTX
  keeps job states for *at most* 24 hours and may drop them sooner, after which the key counts as new. So after one hour
  `jobs wait` asks before sending again.
- **Uploads.** A signed URL creates its object once (`x-goog-if-generation-match: 0`), so each retry requests a new one.
- **Downloads.** Result addresses expire after an hour. A failed download asks for the job state again, which returns
  new ones. Name conflicts are refused before paying, but get a number afterwards: a paid result is never thrown away.
- **Input limits** (frames, sizes) only warn, because LTX may change them. Options with a fixed set of values are errors.
- **HDR price** doubles on 2027-01-01. The price list names no time zone; reelq switches at 00:00 UTC.
- `REELQ_API_BASE` is for the tests and only accepts `http://127.0.0.1:<port>`.
