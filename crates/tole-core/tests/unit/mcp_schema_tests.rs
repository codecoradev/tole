use super::*;

fn args(out: &Value) -> &Value {
    &out["properties"]["arguments"]
}

#[test]
fn the_declared_schema_is_nested_under_arguments() {
    let declared = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "query": {"type": "string", "description": "what to\n  find"},
            "mode": {"enum": ["fast", "deep"]},
        },
        "required": ["query"],
    });
    let out = wire_parameters(&declared).unwrap();
    assert_eq!(out["required"], json!(["arguments"]));
    assert_eq!(args(&out)["required"], json!(["query"]));
    assert_eq!(args(&out)["properties"]["mode"]["enum"][1], "deep");
    assert_eq!(
        args(&out)["properties"]["query"]["description"],
        "what to find"
    );
    assert!(args(&out).get("$schema").is_none());
}

/// `#/$defs/X` resolves from the root, which the nesting moved.
#[test]
fn definitions_move_to_the_root_so_references_still_resolve() {
    let declared = json!({
        "properties": {"f": {"$ref": "#/$defs/F"}},
        "$defs": {"F": {"type": "string"}},
    });
    let out = wire_parameters(&declared).unwrap();
    let target = args(&out)["properties"]["f"]["$ref"].as_str().unwrap();
    let pointer = target.strip_prefix('#').unwrap();
    assert_eq!(out.pointer(pointer), Some(&json!({"type": "string"})));
    assert_eq!(args(&out)["type"], "object", "a missing type is stated");
    for elsewhere in ["#", "#/properties/f", "https://x.test/s.json"] {
        let s = json!({"properties": {"f": {"$ref": elsewhere}}});
        assert_eq!(wire_parameters(&s), None, "{elsewhere}");
    }
}

#[test]
fn an_oversized_deep_or_malformed_schema_is_dropped() {
    let props: Map<String, Value> = (0..400)
        .map(|i| (format!("parameter_{i}"), json!({"type": "string"})))
        .collect();
    assert_eq!(wire_parameters(&json!({ "properties": props })), None);
    let mut deep = json!({"type": "string"});
    for _ in 0..MAX_SCHEMA_DEPTH {
        deep = json!({"type": "object", "properties": {"x": deep}});
    }
    assert_eq!(wire_parameters(&deep), None);
    for bad in [
        json!(null),
        json!("object"),
        json!([]),
        json!({"type": "string"}),
        json!({"type": ["object", "null"]}),
        json!({"properties": ["a"]}),
        json!({"$id": "https://x.test/s"}),
    ] {
        assert_eq!(wire_parameters(&bad), None, "{bad}");
    }
}

#[test]
fn server_strings_are_cleaned_and_a_name_that_would_change_drops_the_schema() {
    let long = "x".repeat(5000);
    let out = wire_parameters(&json!({
        "description": "a\u{1b}[2J\u{202e}b",
        "properties": {"q": {"type": "string", "description": long}},
    }))
    .unwrap();
    let text = out.to_string();
    assert!(!text.contains('\u{202e}') && !text.contains("\\u001b"));
    assert_eq!(args(&out)["description"], "a\\u{1b}[2J\\u{202e}b");
    let d = args(&out)["properties"]["q"]["description"]
        .as_str()
        .unwrap();
    assert_eq!(d.chars().count(), MAX_PROSE_CHARS + 1);
    for bad in [
        json!({"properties": {"a\u{200b}": {}}}),
        json!({"required": ["a\u{200b}"]}),
        json!({"properties": {"a": {"enum": ["x\u{202e}"]}}}),
    ] {
        assert_eq!(wire_parameters(&bad), None, "{bad}");
    }
    // A property may be called like a prose keyword.
    let named =
        json!({"properties": {"description": {"type": "string"}}, "required": ["description"]});
    assert!(wire_parameters(&named).is_some());
}

/// A sample value the model may copy is exact or absent.
#[test]
fn a_default_is_never_altered() {
    let long = "y".repeat(MAX_PROSE_CHARS + 50);
    let deep = (0..MAX_SCHEMA_DEPTH).fold(json!(1), |v, _| json!([v]));
    let out = wire_parameters(&json!({"properties": {
        "deep": {"type": "array", "default": deep},
        "sep": {"type": "string", "default": "\n"},
        "text": {"type": "string", "default": long, "examples": ["a  b"]},
        "default": {"type": "string", "description": "a\nb"},
    }}))
    .unwrap();
    let p = &args(&out)["properties"];
    assert_eq!(p["sep"], json!({"type": "string"}));
    assert_eq!(p["deep"], json!({"type": "array"}));
    assert_eq!(p["text"]["default"], json!(long));
    assert_eq!(p["text"]["examples"], json!(["a  b"]));
    assert_eq!(p["default"]["description"], "a b", "a property's name");
}

#[test]
fn a_dangling_reference_drops_the_schema() {
    for defs in [json!({}), json!({"Other": {}}), json!("F"), json!([])] {
        let s = json!({"properties": {"f": {"$ref": "#/$defs/F"}}, "$defs": defs});
        assert_eq!(wire_parameters(&s), None, "{s}");
    }
}
