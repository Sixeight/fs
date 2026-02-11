use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct BlogConfig {
    username: Option<String>,
    password: Option<String>,
    #[allow(dead_code)]
    local_root: Option<PathBuf>,
    #[allow(dead_code)]
    #[serde(default)]
    omit_domain: Option<bool>,
    owner: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawConfig {
    default: Option<BlogConfig>,
    #[serde(flatten)]
    blogs: HashMap<String, BlogConfig>,
}

#[derive(Debug, Clone)]
pub struct Credential {
    pub username: String,
    pub password: String,
}

pub fn load(workdir: Option<&Path>) -> Result<Credential> {
    let local_path = local_config_path(workdir);
    let global_path = global_config_path();

    let local = local_path.and_then(|p| read_config(&p));
    let global = global_path.and_then(|p| read_config(&p));

    let raw = match (local, global) {
        (Some(l), Some(g)) => merge(l, g),
        (Some(l), None) => l,
        (None, Some(g)) => g,
        (None, None) => {
            anyhow::bail!(
                "Config file not found. Create blogsync.yaml or ~/.config/blogsync/config.yaml"
            )
        }
    };

    resolve(raw)
}

fn local_config_path(workdir: Option<&Path>) -> Option<PathBuf> {
    let path = match workdir {
        Some(w) => w.join("blogsync.yaml"),
        None => PathBuf::from("blogsync.yaml"),
    };
    if path.exists() { Some(path) } else { None }
}

fn global_config_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config").join("blogsync").join("config.yaml"))
}

fn read_config(path: &Path) -> Option<RawConfig> {
    let content = std::fs::read_to_string(path).ok()?;
    serde_yml::from_str(&content).ok()
}

fn merge(local: RawConfig, global: RawConfig) -> RawConfig {
    let default = match (local.default, global.default) {
        (Some(l), Some(g)) => Some(merge_blog(l, g)),
        (Some(l), None) => Some(l),
        (None, Some(g)) => Some(g),
        (None, None) => None,
    };

    let mut blogs = global.blogs;
    for (domain, local_blog) in local.blogs {
        let merged = match blogs.remove(&domain) {
            Some(global_blog) => merge_blog(local_blog, global_blog),
            None => local_blog,
        };
        blogs.insert(domain, merged);
    }

    RawConfig { default, blogs }
}

fn merge_blog(local: BlogConfig, global: BlogConfig) -> BlogConfig {
    BlogConfig {
        username: local.username.or(global.username),
        password: local.password.or(global.password),
        local_root: local.local_root.or(global.local_root),
        omit_domain: local.omit_domain.or(global.omit_domain),
        owner: local.owner.or(global.owner),
    }
}

fn resolve(raw: RawConfig) -> Result<Credential> {
    let default = raw.default.unwrap_or(BlogConfig {
        username: None,
        password: None,
        local_root: None,
        omit_domain: None,
        owner: None,
    });

    let env_username = std::env::var("BLOGSYNC_USERNAME").ok();
    let env_password = std::env::var("BLOGSYNC_PASSWORD").ok();

    // Use the first blog's credentials, falling back to defaults and env vars
    let first_blog = raw.blogs.into_values().next();

    let username = first_blog
        .as_ref()
        .and_then(|b| b.username.clone())
        .or_else(|| default.username.clone())
        .or_else(|| env_username.clone())
        .context("No username configured")?;

    let password = first_blog
        .as_ref()
        .and_then(|b| b.password.clone())
        .or_else(|| default.password.clone())
        .or_else(|| env_password.clone())
        .context("No password configured")?;

    // Fotolife API uses owner (hatena-id) as username
    let owner = first_blog
        .as_ref()
        .and_then(|b| b.owner.clone())
        .or_else(|| default.owner.clone());
    let username = owner.unwrap_or(username);

    Ok(Credential { username, password })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_basic() {
        let raw = RawConfig {
            default: None,
            blogs: HashMap::from([(
                "example.hatenablog.com".to_string(),
                BlogConfig {
                    username: Some("testuser".to_string()),
                    password: Some("testpass".to_string()),
                    local_root: Some(PathBuf::from("/tmp/blog")),
                    omit_domain: None,
                    owner: None,
                },
            )]),
        };

        let cred = resolve(raw).unwrap();
        assert_eq!(cred.username, "testuser");
        assert_eq!(cred.password, "testpass");
    }

    #[test]
    fn test_resolve_with_owner() {
        let raw = RawConfig {
            default: None,
            blogs: HashMap::from([(
                "team.hatenablog.com".to_string(),
                BlogConfig {
                    username: Some("member".to_string()),
                    password: Some("pass".to_string()),
                    local_root: Some(PathBuf::from("/tmp")),
                    omit_domain: None,
                    owner: Some("teamowner".to_string()),
                },
            )]),
        };

        let cred = resolve(raw).unwrap();
        assert_eq!(cred.username, "teamowner");
        assert_eq!(cred.password, "pass");
    }

    #[test]
    fn test_resolve_with_default() {
        let raw = RawConfig {
            default: Some(BlogConfig {
                username: Some("defaultuser".to_string()),
                password: Some("defaultpass".to_string()),
                local_root: None,
                omit_domain: None,
                owner: None,
            }),
            blogs: HashMap::new(),
        };

        // No blogs, falls back to default
        let cred = resolve(raw).unwrap();
        assert_eq!(cred.username, "defaultuser");
        assert_eq!(cred.password, "defaultpass");
    }

    #[test]
    fn test_resolve_missing_credentials() {
        let raw = RawConfig {
            default: None,
            blogs: HashMap::new(),
        };

        assert!(resolve(raw).is_err());
    }

    #[test]
    fn test_parse_yaml() {
        let yaml = r#"
example.hatenablog.com:
  username: testuser
  password: testpass
  local_root: /tmp/blog
"#;
        let raw: RawConfig = serde_yml::from_str(yaml).unwrap();
        let cred = resolve(raw).unwrap();
        assert_eq!(cred.username, "testuser");
    }
}
