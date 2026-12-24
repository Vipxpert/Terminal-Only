# `layered-rules`

Stateless, zero-harness-dependency Rust crate + JSON stdio binary for layered rules and hybrid boolean exits (`all`, `any`, `none`, `xor`, `not` combining host code signals with AI-reported `words`).

## Snap-in: Rust

```rust
use layered_rules::{step, view, RuleSchema, check_rule};
use serde_json::json;

let rule = json!({
    "id": "deploy",
    "layers": [
        {
            "id": "gate",
            "text": "Verify tests before deploy.",
            "exits": [{
                "when": {"all": [{"words": "ready to deploy"}, {"not": "dirty"}]},
                "go": "run"
            }]
        },
        {"id": "run", "text": "Proceed with deploy."}
    ]
});

assert!(check_rule(&rule, "deploy", &RuleSchema::unrestricted()).is_empty());
let (pos, _fired) = step(&rule, None, &["dirty".into()], Some(&json!(1)));
let (pos, fired) = step(&rule, Some(&pos), &[], None);
let (texts, words) = view(&rule, Some(&pos));
```

## Snap-in: Go / Python / TypeScript (JSON stdio)

Pipe a single JSON request (or pass `--stream` for newline-delimited JSONL):

```bash
echo '{"op":"step","rule":{...},"pos":null,"signals":["dirty"],"report":1}' | layered-rules
```

Supported ops: `pos_new`, `view`, `move`, `step`, `eval`, `applies`, `check`.
