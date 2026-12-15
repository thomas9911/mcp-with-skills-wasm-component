//! `skills/*` methods of the skills extension and the resource methods it relies on.

use crate::registry::{Registry, Skill, SkillFile};
use crate::rpc::{RpcError, string_param};
use serde_json::{Value, json};

pub const EXTENSION_ID: &str = "io.modelcontextprotocol/skills";
const TTL_MS: u64 = 300_000;

/// Adds the fields every cacheable result must carry.
fn complete(mut result: Value) -> Value {
    result["resultType"] = json!("complete");
    result["ttlMs"] = json!(TTL_MS);
    result["cacheScope"] = json!("public");
    result
}

fn skill_entry(skill: &Skill) -> Value {
    let resources: Vec<Value> = skill
        .files
        .iter()
        .map(|f| {
            json!({
                "uri": skill.uri(&f.path),
                "digest": f.digest(),
                "size": f.text.len(),
            })
        })
        .collect();
    json!({
        "uri": skill.uri(crate::registry::MANIFEST_FILE),
        "frontmatter": skill.frontmatter,
        "resources": resources,
    })
}

fn contents(skill: &Skill, file: &SkillFile) -> Value {
    json!({
        "uri": skill.uri(&file.path),
        "mimeType": file.mime_type(),
        "text": file.text,
    })
}

pub fn list(registry: &Registry) -> Value {
    let skills: Vec<Value> = registry.skills().iter().map(skill_entry).collect();
    complete(json!({ "skills": skills }))
}

pub fn get(registry: &Registry, params: Option<&Value>) -> Result<Value, RpcError> {
    let uri = string_param(params, "uri")?;
    let skill = registry
        .skill_by_uri(uri)
        .ok_or_else(|| RpcError::invalid_params(format!("unknown skill `{uri}`")))?;
    Ok(complete(json!({ "skill": skill_entry(skill) })))
}

/// Standard `resources/list`: every skill file.
pub fn resources_list(registry: &Registry) -> Value {
    let resources: Vec<Value> = registry
        .skills()
        .iter()
        .flat_map(|skill| {
            skill.files.iter().map(|f| {
                json!({
                    "uri": skill.uri(&f.path),
                    "name": f.path,
                    "mimeType": f.mime_type(),
                })
            })
        })
        .collect();
    json!({ "resources": resources })
}

pub fn resources_read(registry: &Registry, params: Option<&Value>) -> Result<Value, RpcError> {
    let uri = string_param(params, "uri")?;
    let (skill, file) = registry
        .file(uri)
        .ok_or_else(|| RpcError::invalid_params(format!("unknown resource `{uri}`")))?;
    Ok(complete(json!({ "contents": [contents(skill, file)] })))
}

pub fn directory_read(registry: &Registry, params: Option<&Value>) -> Result<Value, RpcError> {
    let uri = string_param(params, "uri")?;
    let entries = registry
        .directory(uri)
        .ok_or_else(|| RpcError::invalid_params(format!("unknown directory `{uri}`")))?;
    let resources: Vec<Value> = entries
        .iter()
        .map(|e| json!({ "uri": e.uri, "name": e.name, "mimeType": e.mime_type }))
        .collect();
    Ok(complete(json!({ "resources": resources })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> &'static Registry {
        Registry::embedded().unwrap()
    }

    #[test]
    fn list_has_manifest_with_digest_and_size() {
        let out = list(registry());
        assert_eq!(out["resultType"], "complete");
        assert_eq!(out["cacheScope"], "public");
        let skill = &out["skills"][0];
        assert_eq!(skill["uri"], "skill://example-skill/SKILL.md");
        assert_eq!(skill["frontmatter"]["name"], "example-skill");
        assert_eq!(skill["resources"].as_array().unwrap().len(), 2);
        assert!(skill["resources"][0]["digest"].as_str().unwrap().starts_with("sha256:"));
        assert!(skill["resources"][0]["size"].as_u64().unwrap() > 0);
    }

    #[test]
    fn get_returns_entry_and_rejects_unknown() {
        let ok = get(registry(), Some(&json!({ "uri": "skill://example-skill/SKILL.md" }))).unwrap();
        assert_eq!(ok["skill"]["frontmatter"]["name"], "example-skill");
        let bad = get(registry(), Some(&json!({ "uri": "skill://nope/SKILL.md" })));
        assert_eq!(bad.unwrap_err().code, crate::rpc::INVALID_PARAMS);
        let not_manifest =
            get(registry(), Some(&json!({ "uri": "skill://example-skill/references/checklist.md" })));
        assert!(not_manifest.is_err());
    }

    #[test]
    fn read_returns_text_matching_manifest_size() {
        let out =
            resources_read(registry(), Some(&json!({ "uri": "skill://example-skill/SKILL.md" })))
                .unwrap();
        let c = &out["contents"][0];
        assert_eq!(c["mimeType"], "text/markdown");
        let listed = list(registry());
        assert_eq!(c["text"].as_str().unwrap().len(), listed["skills"][0]["resources"][0]["size"]);
        assert!(resources_read(registry(), Some(&json!({ "uri": "skill://x/y" }))).is_err());
    }

    #[test]
    fn directory_read_lists_children() {
        let out = directory_read(registry(), Some(&json!({ "uri": "skill://example-skill/references" })))
            .unwrap();
        assert_eq!(out["resources"][0]["name"], "checklist.md");
        assert!(directory_read(registry(), Some(&json!({ "uri": "skill://example-skill/zzz" }))).is_err());
    }

    #[test]
    fn resources_list_includes_every_file() {
        assert_eq!(resources_list(registry())["resources"].as_array().unwrap().len(), 2);
    }
}
