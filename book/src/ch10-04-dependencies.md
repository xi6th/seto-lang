# Dependencies and the Lock File

If two people build the same source a week apart, they may have different dependency releases
available. The lock file gives both builds a specific set of versions and sources to start
from.

## Declare a requirement

Put dependencies in `[dependencies]` in `seto.toml`. For a sibling package named `utils`,
use the following entry when developing the pair locally.

```toml
[dependencies]
utils = { path = "../utils" }
```

A registry dependency such as `mathx = "1.2"` permits compatible releases within that major
version. Git dependencies can select a tag, branch or revision.

## Keep builds reproducible

The manifest says which versions are allowed. `seto.lock` records the versions and sources
actually selected. Commit it for an application and use `seto build --locked` when the build
must use that resolution. Use `seto tree` to inspect it and `seto update` when you intend to
refresh dependencies.
