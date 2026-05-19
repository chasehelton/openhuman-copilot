//! Environment-driven configuration. See README for documentation.

use std::collections::HashMap;
use std::env;
use std::net::SocketAddr;

use anyhow::{Context, Result, anyhow};

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: String,
    /// `None` means auth is intentionally disabled (only allowed on loopback).
    pub api_key: Option<String>,
    pub default_model: String,
    /// Map of openhuman tier name → real Copilot model id.
    pub model_aliases: HashMap<String, String>,
    pub request_timeout_secs: u64,
    /// Optional explicit path to the `copilot` binary. If `None`, the SDK's
    /// resolver runs (`COPILOT_CLI_PATH` env → embedded CLI → `$PATH`).
    pub copilot_cli_path: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let bind = env::var("OPENHUMAN_COPILOT_BIND").unwrap_or_else(|_| "127.0.0.1:9000".into());

        let auth_mode = env::var("OPENHUMAN_COPILOT_AUTH").unwrap_or_else(|_| "bearer".into());
        let api_key = match auth_mode.as_str() {
            "bearer" | "" => {
                let key = env::var("OPENHUMAN_COPILOT_API_KEY")
                    .context("OPENHUMAN_COPILOT_API_KEY is required (unset OPENHUMAN_COPILOT_AUTH=disabled to skip auth on loopback)")?;
                if key.len() < 16 {
                    return Err(anyhow!(
                        "OPENHUMAN_COPILOT_API_KEY is too short — use at least 16 chars"
                    ));
                }
                Some(key)
            }
            "disabled" | "none" | "off" => {
                // Refuse to disable auth unless we're bound to loopback. Anything
                // else means we'd accept unauthenticated traffic over the network.
                let parsed: SocketAddr = bind.parse().map_err(|e| {
                    anyhow!("OPENHUMAN_COPILOT_BIND {bind:?} is not a valid socket addr: {e}")
                })?;
                if !parsed.ip().is_loopback() {
                    return Err(anyhow!(
                        "OPENHUMAN_COPILOT_AUTH=disabled is only allowed when bound to a loopback address; bind={bind}"
                    ));
                }
                None
            }
            other => {
                return Err(anyhow!(
                    "OPENHUMAN_COPILOT_AUTH must be one of: bearer, disabled (got {other:?})"
                ));
            }
        };

        let default_model =
            env::var("OPENHUMAN_COPILOT_DEFAULT_MODEL").unwrap_or_else(|_| "claude-sonnet-4.5".into());

        let aliases_str = env::var("OPENHUMAN_COPILOT_MODEL_ALIASES").unwrap_or_else(|_| {
            // OpenHuman tier names → models that accept the Copilot CLI's
            // default reasoning_effort. gpt-4o is intentionally avoided as
            // the Copilot API rejects reasoning_effort for it; gpt-5 isn't
            // available on every subscription tier.
            "reasoning-v1=claude-opus-4.7,agentic-v1=claude-sonnet-4.5,coding-v1=claude-sonnet-4.5,chat-v1=claude-sonnet-4.5,hint:reasoning=claude-opus-4.7,hint:agentic=claude-sonnet-4.5,hint:coding=claude-sonnet-4.5,hint:chat=claude-sonnet-4.5".into()
        });
        let model_aliases = parse_aliases(&aliases_str)?;

        let request_timeout_secs = env::var("OPENHUMAN_COPILOT_REQUEST_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(180);

        let copilot_cli_path = env::var("COPILOT_CLI_PATH").ok().filter(|s| !s.is_empty());

        Ok(Self {
            bind,
            api_key,
            default_model,
            model_aliases,
            request_timeout_secs,
            copilot_cli_path,
        })
    }

    pub fn resolve_model<'a>(&'a self, requested: &'a str) -> &'a str {
        if let Some(real) = self.model_aliases.get(requested) {
            return real.as_str();
        }
        if requested.is_empty() {
            return self.default_model.as_str();
        }
        requested
    }
}

fn parse_aliases(s: &str) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for pair in s.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair
            .split_once('=')
            .ok_or_else(|| anyhow!("bad alias entry (missing '='): {pair:?}"))?;
        out.insert(k.trim().to_string(), v.trim().to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_parse() {
        let m = parse_aliases("a=b,c=d, e = f ").unwrap();
        assert_eq!(m.get("a"), Some(&"b".to_string()));
        assert_eq!(m.get("c"), Some(&"d".to_string()));
        assert_eq!(m.get("e"), Some(&"f".to_string()));
    }

    #[test]
    fn aliases_resolve() {
        let cfg = Config {
            bind: "127.0.0.1:9000".into(),
            api_key: Some("0123456789abcdef".into()),
            default_model: "claude-sonnet-4.5".into(),
            model_aliases: parse_aliases("reasoning-v1=claude-opus-4.7").unwrap(),
            request_timeout_secs: 60,
            copilot_cli_path: None,
        };
        assert_eq!(cfg.resolve_model("reasoning-v1"), "claude-opus-4.7");
        assert_eq!(cfg.resolve_model("gpt-4o"), "gpt-4o");
        assert_eq!(cfg.resolve_model(""), "claude-sonnet-4.5");
    }
}
