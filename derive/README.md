# rust-args-parser-derive

Declarative procedural macros for rust-args-parser 4. Enable the `derive` feature
on the main crate and import `Parser`, `Args`, or `Subcommand` from that crate.

```toml
rust-args-parser = { version = "4", features = ["derive"] }
```

- `Parser` supplies the command-line entry points for a named-field struct.
- `Args` contributes reusable fields and groups to a containing command.
- `Subcommand` maps enum variants to command scopes.

All derives use the same parser as the programmatic API. To use a renamed
dependency, set `#[command(crate = ::dependency_alias)]` on the derived type.
See the [main documentation](https://docs.rs/rust-args-parser/4.0.0/rust_args_parser/)
for attributes, examples, input precedence, and validation.
