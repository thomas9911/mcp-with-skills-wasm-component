//! Skills embedded at build time from `skills/`, validated on load.

use include_dir::{Dir, DirEntry, include_dir};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

static EMBEDDED: Dir = include_dir!("$CARGO_MANIFEST_DIR/skills");
static REGISTRY: OnceLock<Result<Registry, String>> = OnceLock::new();

pub const SCHEME: &str = "skill://";
pub const MANIFEST_FILE: &str = "SKILL.md";
pub const DIRECTORY_MIME: &str = "inode/directory";

pub struct SkillFile {
    /// Path relative to the skill root, `/`-separated.
    pub path: String,
    pub text: String,
}

impl SkillFile {
    pub fn digest(&self) -> String {
        format!("sha256:{}", hex::encode(Sha256::digest(self.text.as_bytes())))
    }

    pub fn mime_type(&self) -> &'static str {
        match self.path.rsplit('.').next() {
            Some("md") => "text/markdown",
            Some("json") => "application/json",
            _ => "text/plain",
        }
    }
}

pub struct Skill {
    pub name: String,
    pub frontmatter: Value,
    pub files: Vec<SkillFile>,
}

impl Skill {
    pub fn uri(&self, path: &str) -> String {
        format!("{SCHEME}{}/{path}", self.name)
    }
}

pub struct DirectoryEntry {
    pub uri: String,
    pub name: String,
    pub mime_type: String,
}

pub struct Registry {
    skills: Vec<Skill>,
}

impl Registry {
    /// The skills compiled into this component, loaded once.
    pub fn embedded() -> Result<&'static Registry, &'static str> {
        REGISTRY
            .get_or_init(|| Registry::from_dir(&EMBEDDED))
            .as_ref()
            .map_err(String::as_str)
    }

    pub fn from_dir(root: &Dir) -> Result<Registry, String> {
        let mut skills = root
            .dirs()
            .map(load_skill)
            .collect::<Result<Vec<_>, _>>()?;
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Registry { skills })
    }

    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub fn skill_by_uri(&self, uri: &str) -> Option<&Skill> {
        let (skill, path) = self.split_uri(uri)?;
        (path == MANIFEST_FILE).then_some(skill)
    }

    pub fn file(&self, uri: &str) -> Option<(&Skill, &SkillFile)> {
        let (skill, path) = self.split_uri(uri)?;
        let file = skill.files.iter().find(|f| f.path == path)?;
        Some((skill, file))
    }

    /// Direct children of a skill directory, or `None` if it does not exist.
    pub fn directory(&self, uri: &str) -> Option<Vec<DirectoryEntry>> {
        let rest = uri.strip_prefix(SCHEME)?;
        let (name, dir) = rest.split_once('/').unwrap_or((rest, ""));
        let skill = self.skills.iter().find(|s| s.name == name)?;
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };

        let mut entries: Vec<DirectoryEntry> = Vec::new();
        skill
            .files
            .iter()
            .filter_map(|f| f.path.strip_prefix(&prefix).map(|rel| (f, rel)))
            .for_each(|(file, rel)| match rel.split_once('/') {
                Some((child, _)) => {
                    if !entries.iter().any(|e| e.name == child) {
                        entries.push(DirectoryEntry {
                            uri: skill.uri(&format!("{prefix}{child}")),
                            name: child.to_string(),
                            mime_type: DIRECTORY_MIME.to_string(),
                        });
                    }
                }
                None => entries.push(DirectoryEntry {
                    uri: skill.uri(&file.path),
                    name: rel.to_string(),
                    mime_type: file.mime_type().to_string(),
                }),
            });
        (!entries.is_empty()).then_some(entries)
    }

    fn split_uri<'s, 'u>(&'s self, uri: &'u str) -> Option<(&'s Skill, &'u str)> {
        let (name, path) = uri.strip_prefix(SCHEME)?.split_once('/')?;
        let skill = self.skills.iter().find(|s| s.name == name)?;
        Some((skill, path))
    }
}

fn load_skill(dir: &Dir) -> Result<Skill, String> {
    let name = dir
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("skill directory has no valid name")?
        .to_string();

    let mut files = Vec::new();
    collect_files(dir, dir, &name, &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let manifest = files
        .iter()
        .find(|f| f.path == MANIFEST_FILE)
        .ok_or_else(|| format!("skill `{name}` has no {MANIFEST_FILE}"))?;
    let frontmatter =
        parse_frontmatter(&manifest.text).map_err(|e| format!("skill `{name}`: {e}"))?;
    if frontmatter["name"] != name.as_str() {
        return Err(format!("skill `{name}`: frontmatter name must match directory"));
    }
    Ok(Skill { name, frontmatter, files })
}

fn collect_files(
    root: &Dir,
    dir: &Dir,
    skill: &str,
    out: &mut Vec<SkillFile>,
) -> Result<(), String> {
    dir.entries().iter().try_for_each(|entry| match entry {
        DirEntry::Dir(sub) => collect_files(root, sub, skill, out),
        DirEntry::File(file) => {
            let rel = file
                .path()
                .strip_prefix(root.path())
                .map_err(|e| e.to_string())?
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let text = file
                .contents_utf8()
                .ok_or_else(|| format!("skill `{skill}`: `{rel}` is not UTF-8 text"))?
                .to_string();
            out.push(SkillFile { path: rel, text });
            Ok(())
        }
    })
}

fn parse_frontmatter(text: &str) -> Result<Value, String> {
    let rest = text
        .strip_prefix("---")
        .and_then(|r| r.strip_prefix("\r\n").or_else(|| r.strip_prefix('\n')))
        .ok_or("SKILL.md must start with YAML frontmatter")?;
    let end = rest.find("\n---").ok_or("frontmatter is not terminated by ---")?;
    let value: Value = serde_norway::from_str(&rest[..end]).map_err(|e| e.to_string())?;
    ["name", "description"].iter().try_for_each(|key| {
        match value.get(key).and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => Ok(()),
            _ => Err(format!("frontmatter requires a non-empty `{key}`")),
        }
    })?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embedded() -> &'static Registry {
        Registry::embedded().expect("embedded skills are valid")
    }

    #[test]
    fn loads_example_skill_with_all_files() {
        let skill = &embedded().skills()[0];
        assert_eq!(skill.name, "example-skill");
        assert_eq!(skill.frontmatter["name"], "example-skill");
        let paths: Vec<_> = skill.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["SKILL.md", "references/checklist.md"]);
    }

    #[test]
    fn digest_is_sha256_of_content() {
        let file = SkillFile { path: "a.md".into(), text: "abc".into() };
        assert_eq!(
            file.digest(),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn resolves_files_and_skills_by_uri() {
        let reg = embedded();
        assert!(reg.skill_by_uri("skill://example-skill/SKILL.md").is_some());
        assert!(reg.skill_by_uri("skill://example-skill/references/checklist.md").is_none());
        assert!(reg.file("skill://example-skill/references/checklist.md").is_some());
        assert!(reg.file("skill://example-skill/../x").is_none());
        assert!(reg.file("other://example-skill/SKILL.md").is_none());
    }

    #[test]
    fn lists_directory_children() {
        let reg = embedded();
        let root = reg.directory("skill://example-skill").unwrap();
        let names: Vec<_> = root.iter().map(|e| (e.name.as_str(), e.mime_type.as_str())).collect();
        assert_eq!(names, [("SKILL.md", "text/markdown"), ("references", DIRECTORY_MIME)]);
        let sub = reg.directory("skill://example-skill/references").unwrap();
        assert_eq!(sub[0].uri, "skill://example-skill/references/checklist.md");
        assert!(reg.directory("skill://example-skill/missing").is_none());
        assert!(reg.directory("skill://nope").is_none());
    }

    #[test]
    fn frontmatter_validation() {
        assert!(parse_frontmatter("---\nname: a\ndescription: b\n---\nbody").is_ok());
        assert!(parse_frontmatter("---\r\nname: a\r\ndescription: b\r\n---\r\n").is_ok());
        assert!(parse_frontmatter("no frontmatter").is_err());
        assert!(parse_frontmatter("---\nname: a\n---\n").is_err());
        assert!(parse_frontmatter("---\nname: a\ndescription: b\n").is_err());
        assert!(parse_frontmatter("---\nname: a\ndescription: \"\"\n---\n").is_err());
    }
}
