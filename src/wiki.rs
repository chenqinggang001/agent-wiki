use chrono::Local;
use fs2::FileExt;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const INDEX_FILE: &str = "index.md";
const LOCK_FILE: &str = ".lock";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    Global,
    Project(String),
}

impl Scope {
    pub fn from_option(project: Option<&str>) -> Result<Self, String> {
        match project.map(str::trim) {
            None | Some("") | Some("global") => Ok(Scope::Global),
            Some(name) => {
                validate_segment(name, "project")?;
                Ok(Scope::Project(name.to_string()))
            }
        }
    }

    pub fn project_name(&self) -> Option<&str> {
        match self {
            Scope::Global => None,
            Scope::Project(p) => Some(p.as_str()),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Scope::Global => "global",
            Scope::Project(p) => p.as_str(),
        }
    }

    pub fn dir(&self, root: &Path) -> PathBuf {
        match self {
            Scope::Global => root.join("global"),
            Scope::Project(p) => root.join("projects").join(p),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub slug: String,
    pub project: Option<String>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub updated: String,
    pub content: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexEntry {
    pub slug: String,
    pub project: Option<String>,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LintScopeReport {
    pub scope: String,
    pub notes_count: usize,
    pub broken_links: Vec<BrokenLink>,
    pub index_rebuilt: bool,
    pub index_drift: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrokenLink {
    pub from_slug: String,
    pub target_slug: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrateReport {
    pub scope: String,
    pub imported: usize,
    pub skipped: usize,
    pub files: Vec<String>,
}

pub struct WikiStore {
    root: PathBuf,
}

impl WikiStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_root() -> PathBuf {
        if let Ok(env_dir) = std::env::var("AGENT_WIKI_DIR") {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".agent-wiki")
    }

    pub fn today() -> String {
        Local::now().format("%Y-%m-%d").to_string()
    }

    fn acquire_lock(&self, scope_dir: &Path) -> Result<File, String> {
        fs::create_dir_all(scope_dir)
            .map_err(|e| format!("failed to create directory {}: {e}", scope_dir.display()))?;
        let lock_path = scope_dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("failed to open lock {}: {e}", lock_path.display()))?;
        file.lock_exclusive()
            .map_err(|e| format!("failed to acquire lock {}: {e}", lock_path.display()))?;
        Ok(file)
    }

    pub fn add_note(
        &self,
        scope: &Scope,
        raw_slug: &str,
        summary: &str,
        content: &str,
        category: Option<&str>,
    ) -> Result<Note, String> {
        let slug = normalize_slug(raw_slug)?;
        let summary = clean_summary(summary, content);
        let body = content.trim().to_string();
        if body.is_empty() {
            return Err("content must not be empty".to_string());
        }

        let dir = scope.dir(&self.root);
        let _lock = self.acquire_lock(&dir)?;
        let path = dir.join(format!("{slug}.md"));
        if path.exists() {
            return Err(format!(
                "memory '{slug}' already exists in '{}'; use append_memory or update_memory instead",
                scope.label()
            ));
        }

        let note = Note {
            slug: slug.clone(),
            project: scope.project_name().map(ToOwned::to_owned),
            summary,
            category: category
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            updated: Self::today(),
            content: body,
            path: path.display().to_string(),
        };

        atomic_write(&path, &render_note(&note))?;
        self.rebuild_index_unlocked(scope, &dir)?;
        Ok(note)
    }

    pub fn append_note(
        &self,
        scope: &Scope,
        raw_slug: &str,
        addition: &str,
        summary: Option<&str>,
    ) -> Result<Note, String> {
        let slug = normalize_slug(raw_slug)?;
        let addition_trimmed = addition.trim();
        if addition_trimmed.is_empty() {
            return Err("addition content must not be empty".to_string());
        }

        let dir = scope.dir(&self.root);
        let _lock = self.acquire_lock(&dir)?;
        let path = dir.join(format!("{slug}.md"));
        if !path.exists() {
            return Err(format!(
                "memory '{slug}' not found in '{}'",
                scope.label()
            ));
        }

        let mut note = read_note_file(&path, scope)?;
        let today = Self::today();
        let entry = format_dated_addition(&today, addition_trimmed);
        if note.content.is_empty() {
            note.content = entry;
        } else {
            note.content = format!("{}\n\n{}", note.content.trim_end(), entry);
        }
        if let Some(new_sum) = summary.map(str::trim).filter(|s| !s.is_empty()) {
            note.summary = one_line(new_sum);
        }
        note.updated = today;

        atomic_write(&path, &render_note(&note))?;
        self.rebuild_index_unlocked(scope, &dir)?;
        Ok(note)
    }

    pub fn update_note(
        &self,
        scope: &Scope,
        raw_slug: &str,
        content: &str,
        summary: Option<&str>,
        category: Option<&str>,
    ) -> Result<Note, String> {
        let slug = normalize_slug(raw_slug)?;
        let body = content.trim().to_string();
        if body.is_empty() {
            return Err("content must not be empty".to_string());
        }

        let dir = scope.dir(&self.root);
        let _lock = self.acquire_lock(&dir)?;
        let path = dir.join(format!("{slug}.md"));
        if !path.exists() {
            return Err(format!(
                "memory '{slug}' not found in '{}'",
                scope.label()
            ));
        }

        let mut note = read_note_file(&path, scope)?;
        note.content = body;
        if let Some(new_sum) = summary.map(str::trim).filter(|s| !s.is_empty()) {
            note.summary = one_line(new_sum);
        }
        if let Some(new_cat) = category.map(str::trim).filter(|s| !s.is_empty()) {
            note.category = Some(new_cat.to_string());
        }
        note.updated = Self::today();

        atomic_write(&path, &render_note(&note))?;
        self.rebuild_index_unlocked(scope, &dir)?;
        Ok(note)
    }

    pub fn get_note(&self, scope: &Scope, raw_slug: &str) -> Result<Note, String> {
        let slug = normalize_slug(raw_slug)?;
        let path = scope.dir(&self.root).join(format!("{slug}.md"));
        if !path.exists() {
            return Err(format!(
                "memory '{slug}' not found in '{}'",
                scope.label()
            ));
        }
        read_note_file(&path, scope)
    }

    /// Move the note to the OS Trash / Recycle Bin and rebuild index.md.
    pub fn delete_note(&self, scope: &Scope, raw_slug: &str) -> Result<String, String> {
        let slug = normalize_slug(raw_slug)?;
        let dir = scope.dir(&self.root);
        let _lock = self.acquire_lock(&dir)?;
        let path = dir.join(format!("{slug}.md"));
        if !path.exists() {
            return Err(format!(
                "memory '{slug}' not found in '{}'",
                scope.label()
            ));
        }
        trash::delete(&path)
            .map_err(|e| format!("failed to move {} to trash: {e}", path.display()))?;
        self.rebuild_index_unlocked(scope, &dir)?;
        Ok(format!("Moved '{slug}' ({}) to Trash", scope.label()))
    }

    pub fn list_notes_in_scope(&self, scope: &Scope) -> Result<Vec<Note>, String> {
        let dir = scope.dir(&self.root);
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut notes = Vec::new();
        let entries = fs::read_dir(&dir)
            .map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !name.ends_with(".md") || name == INDEX_FILE || name.starts_with('.') {
                continue;
            }
            if let Ok(note) = read_note_file(&path, scope) {
                notes.push(note);
            }
        }
        notes.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(notes)
    }

    pub fn list_entries(&self, project: Option<&str>) -> Result<Vec<IndexEntry>, String> {
        let scopes = self.resolve_query_scopes(project)?;
        let mut out = Vec::new();
        for scope in scopes {
            for n in self.list_notes_in_scope(&scope)? {
                out.push(IndexEntry {
                    slug: n.slug,
                    project: n.project,
                    summary: n.summary,
                    category: n.category,
                    updated: n.updated,
                });
            }
        }
        Ok(out)
    }

    pub fn list_all_scopes(&self) -> Result<Vec<Scope>, String> {
        let mut scopes = Vec::new();
        if self.root.join("global").is_dir() {
            scopes.push(Scope::Global);
        }
        let projects_dir = self.root.join("projects");
        if projects_dir.is_dir() {
            let mut names = Vec::new();
            let entries = fs::read_dir(&projects_dir)
                .map_err(|e| format!("failed to read {}: {e}", projects_dir.display()))?;
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                        if !name.starts_with('.') {
                            names.push(name.to_string());
                        }
                    }
                }
            }
            names.sort();
            for n in names {
                scopes.push(Scope::Project(n));
            }
        }
        Ok(scopes)
    }

    /// Scopes searched/listed when `project` is provided: `[Project(p), Global]`.
    /// When `project` is None or empty: all scopes.
    /// When `project` is `"global"`: `[Global]`.
    pub fn resolve_query_scopes(&self, project: Option<&str>) -> Result<Vec<Scope>, String> {
        match project.map(str::trim) {
            None | Some("") => self.list_all_scopes(),
            Some("global") => Ok(vec![Scope::Global]),
            Some(p) => {
                validate_segment(p, "project")?;
                Ok(vec![Scope::Project(p.to_string()), Scope::Global])
            }
        }
    }

    pub fn read_index_raw(&self, scope: &Scope) -> Option<String> {
        let path = scope.dir(&self.root).join(INDEX_FILE);
        fs::read_to_string(path).ok().filter(|s| !s.trim().is_empty())
    }

    pub fn lint(&self, project: Option<&str>, fix: bool) -> Result<Vec<LintScopeReport>, String> {
        let scopes = match project.map(str::trim) {
            None | Some("") => self.list_all_scopes()?,
            Some(p) => vec![Scope::from_option(Some(p))?],
        };

        let mut reports = Vec::new();
        for scope in scopes {
            let dir = scope.dir(&self.root);
            if !dir.is_dir() {
                continue;
            }
            let _lock = self.acquire_lock(&dir)?;
            let notes = self.list_notes_in_scope(&scope)?;
            let known_slugs: BTreeSet<&str> = notes.iter().map(|n| n.slug.as_str()).collect();
            let global_notes = if scope != Scope::Global {
                self.list_notes_in_scope(&Scope::Global)?
            } else {
                Vec::new()
            };
            let global_slugs: BTreeSet<&str> =
                global_notes.iter().map(|n| n.slug.as_str()).collect();

            let mut broken = Vec::new();
            for n in &notes {
                for target in extract_wikilinks(&n.content) {
                    let norm = target.strip_suffix(".md").unwrap_or(&target);
                    if !known_slugs.contains(norm) && !global_slugs.contains(norm) {
                        broken.push(BrokenLink {
                            from_slug: n.slug.clone(),
                            target_slug: target,
                        });
                    }
                }
            }

            let expected_index = render_index(&notes);
            let index_path = dir.join(INDEX_FILE);
            let current_index = fs::read_to_string(&index_path).unwrap_or_default();
            let index_drift = current_index != expected_index;
            let mut rebuilt = false;
            if fix && (index_drift || !index_path.exists()) {
                atomic_write(&index_path, &expected_index)?;
                rebuilt = true;
            }

            reports.push(LintScopeReport {
                scope: scope.label().to_string(),
                notes_count: notes.len(),
                broken_links: broken,
                index_rebuilt: rebuilt,
                index_drift,
            });
        }
        Ok(reports)
    }

    pub fn migrate_claude_dir(
        &self,
        source_dir: &Path,
        scope: &Scope,
        overwrite: bool,
    ) -> Result<MigrateReport, String> {
        if !source_dir.is_dir() {
            return Err(format!("source directory not found: {}", source_dir.display()));
        }

        let dir = scope.dir(&self.root);
        let _lock = self.acquire_lock(&dir)?;

        let mut entries: Vec<PathBuf> = fs::read_dir(source_dir)
            .map_err(|e| format!("failed to read {}: {e}", source_dir.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|s| s.to_str()) == Some("md")
                    && p.file_name().and_then(|s| s.to_str()) != Some("MEMORY.md")
                    && p.file_name().and_then(|s| s.to_str()) != Some(INDEX_FILE)
            })
            .collect();
        entries.sort();

        let mut imported = 0usize;
        let mut skipped = 0usize;
        let mut imported_files = Vec::new();

        for src in entries {
            let stem = src
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| format!("invalid filename: {}", src.display()))?;
            let slug = normalize_slug(stem)?;
            let dest = dir.join(format!("{slug}.md"));
            if dest.exists() && !overwrite {
                skipped += 1;
                continue;
            }

            let raw = fs::read_to_string(&src)
                .map_err(|e| format!("failed to read {}: {e}", src.display()))?;
            let parsed = parse_markdown(&raw, &slug);

            let updated = parsed
                .updated
                .as_deref()
                .and_then(|s| s.get(..10))
                .filter(|s| looks_like_date(s))
                .map(ToOwned::to_owned)
                .unwrap_or_else(Self::today);

            let note = Note {
                slug: slug.clone(),
                project: scope.project_name().map(ToOwned::to_owned),
                summary: clean_summary(&parsed.summary, &parsed.content),
                category: parsed.category,
                updated,
                content: parsed.content,
                path: dest.display().to_string(),
            };

            atomic_write(&dest, &render_note(&note))?;
            imported += 1;
            imported_files.push(slug);
        }

        self.rebuild_index_unlocked(scope, &dir)?;

        Ok(MigrateReport {
            scope: scope.label().to_string(),
            imported,
            skipped,
            files: imported_files,
        })
    }

    fn rebuild_index_unlocked(&self, scope: &Scope, dir: &Path) -> Result<(), String> {
        let notes = self.list_notes_in_scope(scope)?;
        let content = render_index(&notes);
        atomic_write(&dir.join(INDEX_FILE), &content)
    }
}

pub fn normalize_slug(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let slug = trimmed.strip_suffix(".md").unwrap_or(trimmed).trim();
    validate_segment(slug, "slug")?;
    if slug.eq_ignore_ascii_case("index") || slug.eq_ignore_ascii_case("memory") {
        return Err(format!("slug '{slug}' is reserved"));
    }
    Ok(slug.to_string())
}

fn validate_segment(val: &str, field: &str) -> Result<(), String> {
    if val.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if val.starts_with('.') || val.contains("..") || val.contains('/') || val.contains('\\') || val.contains('\0') {
        return Err(format!("invalid {field}: '{val}'"));
    }
    if val.chars().any(|c| c.is_control()) {
        return Err(format!("{field} contains control characters"));
    }
    Ok(())
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_summary(summary: &str, content: &str) -> String {
    let s = one_line(summary.trim());
    if !s.is_empty() {
        return s;
    }
    let first = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let cleaned = one_line(first.trim_start_matches('#').trim());
    truncate_chars(&cleaned, 140)
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn looks_like_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn starts_with_date(text: &str) -> bool {
    let stripped = text
        .trim_start()
        .trim_start_matches(['-', '*', '#', ' ']);
    looks_like_date(stripped)
}

fn format_dated_addition(today: &str, addition: &str) -> String {
    if starts_with_date(addition) {
        return addition.to_string();
    }
    if addition.contains('\n') {
        format!("### {today}\n\n{addition}")
    } else {
        format!("- {today}: {addition}")
    }
}

fn yaml_scalar(val: &str) -> String {
    let needs_quote = val.is_empty()
        || val.starts_with([' ', '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`'])
        || val.ends_with(' ')
        || val.contains(": ")
        || val.contains(" #")
        || val.contains('\n')
        || val.contains('"');
    if needs_quote {
        serde_json::to_string(val).unwrap_or_else(|_| format!("\"{}\"", val.replace('"', "\\\"")))
    } else {
        val.to_string()
    }
}

fn unquote_yaml(val: &str) -> String {
    let v = val.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        if let Ok(parsed) = serde_json::from_str::<String>(v) {
            return parsed;
        }
    }
    if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        return v[1..v.len() - 1].replace("''", "'");
    }
    v.to_string()
}

fn render_note(note: &Note) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("name: {}\n", yaml_scalar(&note.slug)));
    out.push_str(&format!("description: {}\n", yaml_scalar(&note.summary)));
    if let Some(cat) = &note.category {
        out.push_str(&format!("category: {}\n", yaml_scalar(cat)));
    }
    out.push_str(&format!("updated: {}\n", yaml_scalar(&note.updated)));
    out.push_str("---\n\n");
    out.push_str(note.content.trim());
    out.push('\n');
    out
}

fn render_index(notes: &[Note]) -> String {
    let mut out = String::new();
    for n in notes {
        out.push_str(&format!(
            "- [[{}]] — {}\n",
            n.slug,
            truncate_chars(&n.summary, 140)
        ));
    }
    out
}

struct ParsedMarkdown {
    summary: String,
    category: Option<String>,
    updated: Option<String>,
    content: String,
}

fn parse_markdown(raw: &str, fallback_slug: &str) -> ParsedMarkdown {
    let normalized = raw.replace("\r\n", "\n");
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let body = if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end_idx) = rest.find("\n---\n") {
            let fm = &rest[..end_idx];
            for line in fm.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    if !key.is_empty() && !val.is_empty() {
                        fields.insert(key.to_string(), unquote_yaml(val));
                    }
                }
            }
            rest[end_idx + 5..].trim().to_string()
        } else {
            normalized.trim().to_string()
        }
    } else {
        normalized.trim().to_string()
    };

    let summary = fields
        .get("description")
        .or_else(|| fields.get("summary"))
        .cloned()
        .unwrap_or_else(|| {
            let first = body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or(fallback_slug);
            truncate_chars(&one_line(first.trim_start_matches('#').trim()), 140)
        });

    let category = fields
        .get("category")
        .or_else(|| fields.get("type"))
        .cloned();
    let updated = fields
        .get("updated")
        .or_else(|| fields.get("modified"))
        .cloned();

    ParsedMarkdown {
        summary,
        category,
        updated,
        content: body,
    }
}

fn read_note_file(path: &Path, scope: &Scope) -> Result<Note, String> {
    let slug = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("invalid note path: {}", path.display()))?
        .to_string();
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let parsed = parse_markdown(&raw, &slug);
    Ok(Note {
        slug,
        project: scope.project_name().map(ToOwned::to_owned),
        summary: parsed.summary,
        category: parsed.category,
        updated: parsed.updated.unwrap_or_default(),
        content: parsed.content,
        path: path.display().to_string(),
    })
}

fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("invalid path: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    let tmp_name = format!(
        ".{}.tmp.{}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);
    {
        let mut f = File::create(&tmp_path)
            .map_err(|e| format!("failed to create temp file {}: {e}", tmp_path.display()))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("failed to write temp file: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("failed to sync temp file: {e}"))?;
    }
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("failed to rename temp file to {}: {e}", path.display())
    })
}

pub fn extract_wikilinks(content: &str) -> Vec<String> {
    let mut links = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'[' && bytes[i + 1] == b'[' {
            if let Some(rel_end) = content[i + 2..].find("]]") {
                let inner = &content[i + 2..i + 2 + rel_end];
                if !inner.contains('\n') && !inner.is_empty() {
                    // Handle [[target|alias]] and [[target#heading]]
                    let target = inner
                        .split('|')
                        .next()
                        .unwrap_or(inner)
                        .split('#')
                        .next()
                        .unwrap_or(inner)
                        .trim();
                    if !target.is_empty() {
                        links.push(target.to_string());
                    }
                }
                i = i + 2 + rel_end + 2;
                continue;
            }
        }
        i += 1;
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(label: &str) -> (WikiStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "agent-wiki-store-{}-{}",
            label,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (WikiStore::new(dir.clone()), dir)
    }

    #[test]
    fn crud_append_and_lint_roundtrip() {
        let (store, dir) = temp_store("crud");
        let scope = Scope::Project("demo".to_string());

        let added = store
            .add_note(
                &scope,
                "deploy-guide",
                "部署指南：含端口与重启步骤",
                "服务器在 10.0.0.1，关联 [[missing-link]]。",
                Some("reference"),
            )
            .unwrap();
        assert_eq!(added.slug, "deploy-guide");
        assert!(store.read_index_raw(&scope).unwrap().contains("deploy-guide"));

        // Append without date -> auto-prefixed
        let appended = store
            .append_note(&scope, "deploy-guide", "升级到新版本", Some("部署指南：已升级新版"))
            .unwrap();
        assert!(appended.content.contains(&format!("- {}: 升级到新版本", WikiStore::today())));
        assert_eq!(appended.summary, "部署指南：已升级新版");

        // Append with explicit date -> no duplicate prefix
        let appended2 = store
            .append_note(&scope, "deploy-guide", "- 2026-12-13: 二次确认", None)
            .unwrap();
        assert!(appended2.content.contains("- 2026-12-13: 二次确认"));
        assert!(!appended2.content.contains(": - 2026-12-13"));

        // Lint detects broken wikilink
        let reports = store.lint(Some("demo"), true).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].broken_links.len(), 1);
        assert_eq!(reports[0].broken_links[0].target_slug, "missing-link");

        // Update works
        let updated = store
            .update_note(&scope, "deploy-guide", "新版正文", None, None)
            .unwrap();
        assert_eq!(updated.content, "新版正文");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_claude_preserves_nested_metadata() {
        let (store, dir) = temp_store("migrate");
        let src = dir.join("claude_src");
        fs::create_dir_all(&src).unwrap();
        fs::write(
            src.join("MEMORY.md"),
            "- [test](test-note.md) — index\n",
        )
        .unwrap();
        fs::write(
            src.join("test-note.md"),
            "---\nname: test-note\ndescription: 示例摘要\nmetadata:\n  node_type: memory\n  type: feedback\n  modified: 2026-11-06T09:12:52.655Z\n---\n\n正文内容\n",
        )
        .unwrap();

        let scope = Scope::Project("agent".to_string());
        let rep = store.migrate_claude_dir(&src, &scope, false).unwrap();
        assert_eq!(rep.imported, 1);
        let note = store.get_note(&scope, "test-note").unwrap();
        assert_eq!(note.summary, "示例摘要");
        assert_eq!(note.category.as_deref(), Some("feedback"));
        assert_eq!(note.updated, "2026-11-06");
        assert_eq!(note.content, "正文内容");

        let _ = fs::remove_dir_all(&dir);
    }
}
