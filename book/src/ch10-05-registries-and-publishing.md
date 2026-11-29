# Registries and Publishing

Look at the archive as if you had received it from someone else. Check that the source and
manifest are present, then use the dry run to catch packaging or registry setup errors before
uploading anything.

## Build and inspect a release

Run `seto package` to create an archive under `target/package/`. Inspect the archive before
publishing and confirm the version in `seto.toml`. Published dependencies must come from the
registry, so replace local path and Git entries before this step.

## Check publication before writing

Run `seto publish --dry-run` with your configured registry to validate the release without
writing it. A writable local registry accepts publication directly. For Git and HTTP
registries, the command prints how to upload the archive and append the index entry.

Each release has a checksum that the client verifies before unpacking. An existing version
cannot be overwritten. Increment the version when publishing a correction.
