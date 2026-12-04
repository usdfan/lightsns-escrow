# Third-party notices

- Lucide original SVG assets: `frontend/icons/`. Complete upstream ISC and MIT notices are in `frontend/icons/LICENSE.txt`; pinned source URLs and checksums are in `frontend/icons/SOURCES.json`. They retain their upstream licenses.
- Rust dependencies are pinned by `Cargo.lock` and retain their respective upstream licenses. They are fetched during compilation, not copied into this source repository.
- The module targets the public LightSNS WASI P2 host interface in `wit/module.wit`. The LightSNS server and its source code are not included or licensed by this repository.
