//! The `/mcp:<server>:<prompt>` chat line (#213).

/// `(server, prompt, args)` of a parsed `/mcp:` chat command.
pub type PromptCommand = (String, String, std::collections::BTreeMap<String, String>);

/// Parse a chat line `/mcp:<server>:<prompt> [key=value ...]`. `None` =
/// not a prompt command; `Some(Err)` = malformed. Values cannot contain
/// whitespace (no quoting yet; add when a real prompt needs it).
pub fn parse_prompt_command(line: &str) -> Option<Result<PromptCommand, String>> {
    let rest = line.strip_prefix("/mcp:")?;
    let mut tokens = rest.split_whitespace();
    let parsed = (|| {
        let (server, prompt) = tokens
            .next()
            .and_then(|t| t.split_once(':'))
            .filter(|(s, p)| !s.is_empty() && !p.is_empty())
            .ok_or("usage: /mcp:<server>:<prompt> [key=value ...]")?;
        let mut args = std::collections::BTreeMap::new();
        for t in tokens {
            let (k, v) = t
                .split_once('=')
                .filter(|(k, _)| !k.is_empty())
                .ok_or_else(|| format!("argument {t:?} must be key=value"))?;
            args.insert(k.to_string(), v.to_string());
        }
        Ok((server.to_string(), prompt.to_string(), args))
    })();
    Some(parsed.map_err(|e: String| e))
}
