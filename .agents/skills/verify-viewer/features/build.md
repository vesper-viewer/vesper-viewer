# Build the Rust library

## Sub-features

Build `vesper-core` with the locked dependencies and generate its public documentation.

## How to get to it (user POV)

Open the repository root in a terminal after setup.

## Driving it with Cargo

```sh
cargo build --locked -p vesper-core --message-format=json
cargo doc --locked --no-deps -p vesper-core --message-format=json
```

In each command's JSON output, find the `compiler-artifact` message with `target.name` set to `vesper_core`. Use the paths in `filenames`. Check that the build's `.rlib` file is nonempty. Open the documentation's `index.html` as text and confirm the title includes `vesper_core`.

## Gotchas

`cargo metadata` reports the target root. Setting `CARGO_BUILD_TARGET` can place both artifacts in a target-specific subdirectory. Build success alone says nothing about Second Life connectivity.
