# fs

A CLI tool for [Hatena Fotolife](https://f.hatena.ne.jp/) via AtomPub API.

## Install

```bash
cargo install --path .
```

## Usage

### Upload

```bash
fs upload image.png
fs upload image.png -t "My Photo" -f "Hatena Blog"
```

Prints the CDN URL to stdout. Hatena syntax is printed to stderr.

```
https://cdn-ak.f.st-hatena.com/images/fotolife/u/user/20260211/20260211120000.png
syntax: f:id:user:20260211120000p:image
```

### List

```bash
fs list
```

Prints tab-separated: `issued`, `title`, `image_url`, `edit_url`.

### Delete

```bash
fs delete https://f.hatena.ne.jp/atom/edit/20260211120000
```

The edit URL can be obtained from `fs list`.

## Configuration

Reads credentials from [blogsync](https://github.com/x-motemen/blogsync) config files:

- `./blogsync.yaml` (local, takes priority)
- `~/.config/blogsync/config.yaml` (global)

Environment variables `BLOGSYNC_USERNAME` and `BLOGSYNC_PASSWORD` are also supported.

```yaml
default:
  username: hatena-id
  password: api-key
  local_root: ~/blog
```

## License

MIT
