//! Which provider errors are transient (retried within the turn), read from
//! the error text as it always was; the typed cause of a failure is
//! `provider::failure`, never read from text.

/// Gateway timeouts, rate limits (429), server errors (5xx), connection
/// failures and empty completions are transient (#58, #478). After a
/// failover only the last provider's error counts: an earlier "timeout"
/// must not make a fail-loud 401 look retryable. `http status: ` messages
/// are classified by the parsed code only, so a provider body snippet
/// ("token timeout", "142900 tokens") cannot flip the decision.
///
/// An empty completion retries here but stays fail-loud for FAILOVER
/// (`is_failover_error`): when retries run out the turn fails without
/// trying the reserve.
pub(crate) fn is_transient_provider_error(msg: &str) -> bool {
    const TRANSIENT: [&str; 5] = [
        "timeout",
        "429",
        "connection",
        "stream read",
        crate::openai::EMPTY_COMPLETION,
    ];
    let lead = crate::failover::leading_error(msg);
    if let Some(rest) = lead.strip_prefix("http status: ") {
        let code = rest
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u16>()
            .unwrap_or(0);
        return code == 429 || (500..600).contains(&code);
    }
    // "io: Connection refused" is capitalised by the OS error text.
    let lead = lead.to_ascii_lowercase();
    TRANSIENT.iter().any(|k| lead.contains(k))
}
