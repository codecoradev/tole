#!/bin/sh
# Shared by the Message Standard check in CI (.github/workflows/pr-checks.yml) and by local use:
# reads text on stdin and prints the lines that the team message standard does not allow,
# numbered ("<line>:<text>"). Prints nothing when the text is clean. Exit status: 0 when the
# text was judged (clean or not, the caller decides from the output), 2 when the judging itself
# failed (an invalid pattern): never read that as clean. Self-test:
# scripts/ci/test-message-patterns.sh.
#
# Optional: MESSAGE_EXTRA_PATTERN, an extended regular expression added to the patterns below and
# matched against the same normalised text (CI passes the MESSAGE_STANDARD_PATTERN variable).
#
# Rejected shapes, each on a line of its own (prose that merely mentions a tool is fine):
#   - a Co-Authored-By, Co-Developed-By, Assisted-By or Generated-By trailer, also behind a bullet,
#     a list number, a quote mark, a backtick or an emoji;
#   - a Claude-Session trailer;
#   - a noreply address of an AI vendor or an AI agent account, anywhere;
#   - a link to claude.ai or claude.com (a subdomain such as docs.claude.com is not one);
#   - a footer line "Generated with/by/using/via" (also made, created, written, authored,
#     assisted) whose next words are a tool name (optionally with code, cli, agent, ide, a version),
#     or a markdown link, and where the line goes on with nothing but punctuation or ends.
#
# The text is normalised first, so that disguises read like the plain line: markdown emphasis is
# dropped, an underscore reads as a hyphen, zero-width, direction and variation characters and soft
# hyphens are dropped, every Unicode dash reads as a hyphen, every Unicode space reads as a space,
# the full-width colon reads as a colon, HTML comments and tags are dropped, a few HTML character
# references (&nbsp; &ensp; &emsp; &thinsp; &#32; &#45; &#x20; &#x2d;) are decoded, curly quotes
# read as plain ones.
#
# Two tiers of tool names. A strong name (a product, a vendor, a model family) is taken with an
# optional version or suffix. A weak name (a common word such as ai or cursor) only counts at the
# end of the footer, so "created by cursor movement" and "written by AI agents" stay clean.
strong='(claude|chatgpt|gpt|sonnet|opus|haiku|gemini|fable)(-?[0-9][0-9a-z.]*)?(-[0-9a-z.]+)*|(github )?copilot|anthropic|openai'
weak='ai|an ai|the ai|cursor|codex|aider|devin|windsurf|junie|jules|kiro|cline|replit|lovable'
name="($strong|$weak)([[:space:]]+(code|codex|cli|agent|ide|assistant|sonnet|opus|haiku))*([[:space:]]+v?[0-9][0-9.]*)?"
# After the name: nothing but punctuation up to the end of the line, or an opening bracket, a pipe
# or a colon (an apostrophe is a word, and a comma or a hyphen followed by words is prose).
tail="[[:space:]]*([^a-z0-9'[:space:]]*[[:space:]]*\$|[(<[|:])"
verb='(generated|made|created|written|authored|assisted|co-authored)'
prep='(with|by|using|via)'
# Multi-byte characters as byte sequences (the sed runs in the C locale, bytes only). One
# expression per sequence: POSIX sed has no alternation in a basic expression (macOS).
z1="$(printf '\342\200[\213-\217]')"; z2="$(printf '\342\200[\252-\256]')"; z3="$(printf '\342\201[\240-\244]')"
z4="$(printf '\357\273\277')"; z5="$(printf '\302\255')"; z6="$(printf '\315\217')"
z7="$(printf '\342\201[\246-\251]')"; z8="$(printf '\343\205\244')"; z9="$(printf '\341\240\216')"
z10="$(printf '\357\270[\200-\217]')"
d1="$(printf '\342\200[\220-\225]')"; d2="$(printf '\342\210\222')"; d3="$(printf '\357\271\243')"
d4="$(printf '\342\201\273')"; d5="$(printf '\342\270\272')"; d6="$(printf '\357\274\215')"
s1="$(printf '\342\200[\200-\212]')"; s2="$(printf '\342\200\257')"; s3="$(printf '\302\240')"; s4="$(printf '\343\200\200')"
s5="$(printf '\342\200[\250\251]')"; s6="$(printf '\302\205')"
c1="$(printf '\357\274\232')"
lq="$(printf '\342\200\234')"; rq="$(printf '\342\200\235')"
sq="$(printf '\342\200\230')"; eq="$(printf '\342\200\231')"
trailer='(co-authored|co-developed|assisted|generated)-by'
# A line starts with anything that is not a letter (spaces, quote marks, bullets, numbers, emoji).
start='^[^a-z]*'
# Between the preposition and the name: an optional colon, then anything that is not a letter,
# a digit or a bracket (quotes, backticks, an emoji).
footer="$start$verb[[:space:]]*$prep([[:space:]]*:)?[^a-z0-9[]*(\\[|($name)$tail)"
# A link to claude.ai or claude.com: the host ends at a slash, a query, a fragment, a port, a closing
# bracket, a quote, a comma, a semicolon, or the end of the line; docs.claude.com is another host.
link='(^|[^a-z0-9.-])(www\.)?claude\.(ai|com)(/|\?|#|:[0-9]|[])>",;\\]|\.?$)'
vendor='noreply@(anthropic|openai)\.com|cursoragent@cursor\.com|devin-ai-integration|copilot-swe-agent|[0-9]+\+copilot@users\.noreply'
pattern="$start$trailer[[:space:]]*:|${start}claude-session[[:space:]]*:|$vendor|$link|$footer"
[ -n "${MESSAGE_EXTRA_PATTERN:-}" ] && pattern="$pattern|$MESSAGE_EXTRA_PATTERN"
export LC_ALL=C
# The normalised text is kept in a variable so that a failing normalisation is an error (exit 2),
# never an empty text that reads as clean.
norm="$(tr -d '*' | tr '_\t' '- ' | sed \
  -e "s/$z1//g" -e "s/$z2//g" -e "s/$z3//g" -e "s/$z4//g" -e "s/$z5//g" -e "s/$z6//g" \
  -e "s/$z7//g" -e "s/$z8//g" -e "s/$z9//g" -e "s/$z10//g" \
  -e "s/$d1/-/g" -e "s/$d2/-/g" -e "s/$d3/-/g" -e "s/$d4/-/g" -e "s/$d5/-/g" -e "s/$d6/-/g" \
  -e "s/$s1/ /g" -e "s/$s2/ /g" -e "s/$s3/ /g" -e "s/$s4/ /g" -e "s/$s5/ /g" -e "s/$s6/ /g" \
  -e "s/$c1/:/g" \
  -e "s/$lq/\"/g" -e "s/$rq/\"/g" -e "s/$sq/'/g" -e "s/$eq/'/g" \
  -e 's/<!--[^>]*-->//g' \
  -e 's/<\/\{0,1\}[A-Za-z][A-Za-z0-9]*\( [^>]*\)\{0,1\}>//g' \
  -e 's/&nbsp;/ /g' -e 's/&ensp;/ /g' -e 's/&emsp;/ /g' -e 's/&thinsp;/ /g' -e 's/&#32;/ /g' -e 's/&#x20;/ /g' \
  -e 's/&#45;/-/g' -e 's/&#x2[dD];/-/g')" || { echo "message-patterns: the text could not be normalised" >&2; exit 2; }
printf '%s\n' "$norm" | grep -ainE -e "$pattern"
rc=$?
if [ "$rc" -gt 1 ]; then
  echo "message-patterns: the pattern could not be applied (grep exit $rc)" >&2
  exit 2
fi
exit 0
