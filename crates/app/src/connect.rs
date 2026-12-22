//! Setting agents up to use this app: adding the MCP server to their settings
//! and putting the skill where they look. Only ever done when the user asks.
//!
//! Another program's file is changed only if it can be read whole, only in our
//! own entry, and after a copy of it has been kept.

use std::io::{self, Cursor, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::file;

/// What the server is called in an agent's settings.
const SERVER: &str = "markdown";
const SKILL_NAME: &str = "markdown-editor";
pub const SKILL: &str = include_str!("../../../skills/markdown-editor/SKILL.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Copilot,
    Cursor,
    Antigravity,
    Gemini,
}

pub const AGENTS: [Agent; 7] = [
    Agent::ClaudeCode,
    Agent::ClaudeDesktop,
    Agent::Codex,
    Agent::Copilot,
    Agent::Cursor,
    Agent::Antigravity,
    Agent::Gemini,
];

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Agent::ClaudeCode => "Claude Code",
            Agent::ClaudeDesktop => "Claude Chat",
            Agent::Codex => "Codex",
            Agent::Copilot => "GitHub Copilot",
            Agent::Cursor => "Cursor",
            Agent::Antigravity => "Antigravity",
            Agent::Gemini => "Gemini CLI",
        }
    }

    /// Which program this is, for someone unsure.
    pub fn about(self) -> &'static str {
        match self {
            Agent::ClaudeCode => {
                "Anthropic's coding agent: in a terminal, VS Code, or the Code tab of the \
                 Claude desktop app."
            }
            Agent::ClaudeDesktop => {
                "Chat in the Claude desktop app. Its Code tab picks these servers up too."
            }
            Agent::Codex => "OpenAI's coding agent.",
            Agent::Copilot => "GitHub's agent, in VS Code and on the command line.",
            Agent::Cursor => "The Cursor editor.",
            Agent::Antigravity => "Google's Antigravity app and editor.",
            Agent::Gemini => "Google's command line agent. Antigravity is listed separately.",
        }
    }

    /// The Claude app takes skills only through its own window.
    pub fn takes_skill_by_hand(self) -> bool {
        self == Agent::ClaudeDesktop
    }
}

/// The folders agents keep their settings in, and the program to point them at.
#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub program: PathBuf,
}

impl Places {
    /// `MARKDOWN_AGENT_HOME` names a folder to use instead, for testing.
    pub fn usual() -> Option<Self> {
        let folder = |name| std::env::var_os(name).map(PathBuf::from);
        let program = std::env::current_exe().ok()?;
        Some(match folder("MARKDOWN_AGENT_HOME") {
            Some(root) => Self {
                roaming: root.join("Roaming"),
                local: root.join("Local"),
                home: root,
                program,
            },
            None => Self {
                home: folder("USERPROFILE")?,
                roaming: folder("APPDATA")?,
                local: folder("LOCALAPPDATA")?,
                program,
            },
        })
    }

    /// What on this computer suggests the agent is here: what it is, and where.
    pub fn signs(&self, agent: Agent) -> Vec<(&'static str, PathBuf)> {
        let home = |name: &str| self.home.join(name);
        let all = match agent {
            Agent::ClaudeCode => vec![
                ("Claude Code folder", home(".claude")),
                ("Claude Code settings", home(".claude.json")),
            ],
            Agent::ClaudeDesktop => {
                self.desktop_folders().into_iter().map(|f| ("Claude app", f)).collect()
            }
            Agent::Codex => vec![("Codex folder", home(".codex"))],
            Agent::Copilot => vec![
                ("Copilot folder", home(".copilot")),
                ("VS Code", self.roaming.join("Code")),
            ],
            Agent::Cursor => vec![("Cursor folder", home(".cursor"))],
            Agent::Antigravity => vec![
                ("Antigravity", self.local.join("Programs/Antigravity")),
                ("Antigravity data", home(".gemini/antigravity")),
            ],
            // Antigravity shares `.gemini`, so the folder alone says nothing.
            Agent::Gemini => vec![
                ("Gemini CLI settings", home(".gemini/settings.json")),
                ("Gemini CLI", self.roaming.join("npm/gemini.cmd")),
            ],
        };
        all.into_iter().filter(|(_, path)| path.exists()).collect()
    }

    pub fn found(&self, agent: Agent) -> bool {
        !self.signs(agent).is_empty()
    }

    /// A path as a person would write it, without their user name in it.
    pub fn short(&self, path: &Path) -> String {
        let roots = [("%APPDATA%", &self.roaming), ("%LOCALAPPDATA%", &self.local), ("~", &self.home)];
        for (name, root) in roots {
            if let Ok(rest) = path.strip_prefix(root) {
                return format!("{name}/{}", rest.display()).replace('/', "\\");
            }
        }
        path.display().to_string()
    }

    /// The Claude app from the Microsoft Store sees a folder of its own.
    fn desktop_folders(&self) -> Vec<PathBuf> {
        let packages = std::fs::read_dir(self.local.join("Packages")).into_iter().flatten();
        let stored = packages
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
            .map(|e| e.path().join("LocalCache/Roaming/Claude"));
        std::iter::once(self.roaming.join("Claude")).chain(stored).filter(|p| p.is_dir()).collect()
    }

    fn settings(&self, agent: Agent) -> Vec<PathBuf> {
        let home = |path: &str| vec![self.home.join(path)];
        match agent {
            Agent::ClaudeCode => home(".claude.json"),
            Agent::ClaudeDesktop => {
                let mut folders = self.desktop_folders();
                if folders.is_empty() {
                    folders.push(self.roaming.join("Claude"));
                }
                folders.into_iter().map(|f| f.join("claude_desktop_config.json")).collect()
            }
            Agent::Codex => home(".codex/config.toml"),
            Agent::Copilot => home(".copilot/mcp-config.json"),
            Agent::Cursor => home(".cursor/mcp.json"),
            Agent::Antigravity => {
                let mut files = home(".gemini/config/mcp_config.json");
                // Where earlier versions read it.
                let old = self.home.join(".gemini/antigravity/mcp_config.json");
                if old.exists() {
                    files.push(old);
                }
                files
            }
            Agent::Gemini => home(".gemini/settings.json"),
        }
    }

    fn skill_files(&self, agent: Agent) -> Vec<PathBuf> {
        let skills = match agent {
            Agent::ClaudeCode => ".claude/skills",
            Agent::ClaudeDesktop => return vec![],
            Agent::Codex => ".agents/skills",
            Agent::Copilot => ".copilot/skills",
            Agent::Cursor => ".cursor/skills",
            Agent::Antigravity => ".gemini/config/skills",
            Agent::Gemini => ".gemini/skills",
        };
        let mut folders = vec![skills];
        if agent == Agent::Antigravity
            && self.home.join(".gemini/antigravity/mcp_config.json").exists()
        {
            folders.push(".gemini/antigravity/skills");
        }
        let file = |f: &str| self.home.join(f).join(SKILL_NAME).join("SKILL.md");
        folders.into_iter().map(file).collect()
    }

    fn command(&self) -> String {
        self.program.display().to_string()
    }

    /// Is the server in this agent's settings, pointing here?
    pub fn connected(&self, agent: Agent) -> bool {
        let command = self.command();
        self.settings(agent).iter().all(|path| {
            let Ok(text) = std::fs::read_to_string(path) else { return false };
            if agent == Agent::Codex {
                let parsed = text.parse::<toml_edit::DocumentMut>();
                parsed.is_ok_and(|d| {
                    d.get("mcp_servers")
                        .and_then(|s| s.get(SERVER))
                        .and_then(|s| s.get("command"))
                        .and_then(|c| c.as_str())
                        == Some(&command)
                })
            } else {
                let parsed = serde_json::from_str::<Value>(&text);
                parsed.is_ok_and(|v| v["mcpServers"][SERVER]["command"] == command.as_str())
            }
        })
    }

    pub fn has_skill(&self, agent: Agent) -> bool {
        let files = self.skill_files(agent);
        !files.is_empty()
            && files
                .iter()
                .all(|f| std::fs::read_to_string(f).is_ok_and(|s| same_lines(&s, SKILL)))
    }

    /// Add the server to the agent's settings.
    pub fn connect(&self, agent: Agent) -> io::Result<()> {
        for path in self.settings(agent) {
            let old = match std::fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            let text = old.as_deref().unwrap_or("");
            let new = if agent == Agent::Codex {
                self.with_toml(text)?
            } else {
                self.with_json(agent, text)?
            };
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            if old.is_some() {
                let mut backup = path.clone().into_os_string();
                backup.push(".before-markdown");
                // The first one kept is the one from before we touched it.
                if !Path::new(&backup).exists() {
                    std::fs::copy(&path, backup)?;
                }
            }
            file::write(&path, new.as_bytes())?;
        }
        Ok(())
    }

    /// Take out what this app put in: its server entry, if that still points
    /// here, and its skill. For uninstalling.
    pub fn disconnect(&self, agent: Agent) -> io::Result<()> {
        for path in self.settings(agent) {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if let Some(new) = self.without(agent, &text) {
                file::write(&path, new.as_bytes())?;
            }
        }
        for path in self.skill_files(agent) {
            let ours = std::fs::read_to_string(&path)
                .is_ok_and(|s| s.lines().any(|l| l == format!("name: {SKILL_NAME}")));
            if ours {
                std::fs::remove_file(&path)?;
                // Only if nothing else was put beside it.
                if let Some(folder) = path.parent() {
                    let _ = std::fs::remove_dir(folder);
                }
            }
        }
        Ok(())
    }

    /// The settings without our entry, or `None` if there is none to remove.
    fn without(&self, agent: Agent, text: &str) -> Option<String> {
        let command = self.command();
        let ours = |found: Option<&str>| found.is_some_and(|f| f.eq_ignore_ascii_case(&command));
        if agent == Agent::Codex {
            let mut all: toml_edit::DocumentMut = text.parse().ok()?;
            let servers = all.get_mut("mcp_servers")?.as_table_mut()?;
            if !ours(servers.get(SERVER)?.get("command")?.as_str()) {
                return None;
            }
            servers.remove(SERVER);
            return Some(all.to_string());
        }
        let mut all: Value = serde_json::from_str(text.trim_start_matches('\u{FEFF}')).ok()?;
        let servers = all.get_mut("mcpServers")?.as_object_mut()?;
        if !ours(servers.get(SERVER)?["command"].as_str()) {
            return None;
        }
        // The rest stay in their order.
        servers.shift_remove(SERVER);
        Some(serde_json::to_string_pretty(&all).ok()? + "\n")
    }

    fn with_json(&self, agent: Agent, text: &str) -> io::Result<String> {
        let unreadable = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Its settings file could not be read, so it was left alone.",
            )
        };
        let text = text.trim_start_matches('\u{FEFF}');
        let mut all: Value = if text.trim().is_empty() {
            Value::Object(Map::new())
        } else {
            serde_json::from_str(text).map_err(|_| unreadable())?
        };
        let servers = all
            .as_object_mut()
            .ok_or_else(unreadable)?
            .entry("mcpServers")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(unreadable)?;
        let mut entry = self.entry();
        // Antigravity's entries have no `type`.
        if agent == Agent::Antigravity {
            entry = json!({ "command": self.command(), "args": ["--mcp"] });
        }
        if agent == Agent::Copilot {
            entry["tools"] = json!(["*"]);
        }
        servers.insert(SERVER.into(), entry);
        Ok(serde_json::to_string_pretty(&all)? + "\n")
    }

    fn with_toml(&self, text: &str) -> io::Result<String> {
        let unreadable = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Its settings file could not be read, so it was left alone.",
            )
        };
        let mut all: toml_edit::DocumentMut = text.parse().map_err(|_| unreadable())?;
        let servers = all
            .entry("mcp_servers")
            .or_insert_with(|| {
                let mut table = toml_edit::Table::new();
                // Only `[mcp_servers.markdown]` need be written.
                table.set_implicit(true);
                toml_edit::Item::Table(table)
            })
            .as_table_mut()
            .ok_or_else(unreadable)?;
        let mut server = toml_edit::Table::new();
        server["command"] = toml_edit::value(self.command());
        server["args"] = toml_edit::value(toml_edit::Array::from_iter(["--mcp"]));
        servers.insert(SERVER, toml_edit::Item::Table(server));
        Ok(all.to_string())
    }

    fn entry(&self) -> Value {
        json!({ "type": "stdio", "command": self.command(), "args": ["--mcp"] })
    }

    /// Settings to paste into an agent that is not listed.
    pub fn manual(&self) -> String {
        let all = json!({ "mcpServers": { SERVER: self.entry() } });
        serde_json::to_string_pretty(&all).unwrap_or_default()
    }

    /// Put the skill where the agent looks for it.
    pub fn install_skill(&self, agent: Agent) -> io::Result<PathBuf> {
        let paths = self.skill_files(agent);
        for path in &paths {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            file::write(path, SKILL.as_bytes())?;
        }
        paths.into_iter().next().ok_or_else(|| {
            io::Error::other("It takes skills only through its own window.")
        })
    }
}

/// The skill as a file to hand over: zipped in its folder, as uploading wants,
/// or the bare instructions.
pub fn save_skill(path: &Path) -> io::Result<()> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return file::write(path, SKILL.as_bytes());
    }
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(format!("{SKILL_NAME}/SKILL.md"), options).map_err(io::Error::other)?;
    zip.write_all(SKILL.as_bytes())?;
    file::write(path, &zip.finish().map_err(io::Error::other)?.into_inner())
}

fn same_lines(a: &str, b: &str) -> bool {
    a.lines().eq(b.lines())
}
