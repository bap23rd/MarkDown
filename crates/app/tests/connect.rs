//! Setting agents up, against folders of our own.

use std::path::PathBuf;

use markdown::connect::{AGENTS, Agent, Places, save_skill};
use serde_json::Value;

fn places(name: &str) -> (PathBuf, Places) {
    let root = std::env::temp_dir().join(format!("markdown-connect-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let places = Places {
        home: root.join("home"),
        roaming: root.join("roaming"),
        local: root.join("local"),
        program: r"C:\Apps\MarkDown\markdown.exe".into(),
    };
    (root, places)
}

#[test]
fn each_agent_gets_the_server_and_the_skill() {
    let (root, p) = places("all");
    for agent in AGENTS {
        assert!(!p.found(agent) && !p.connected(agent), "{agent:?}");
        p.connect(agent).unwrap();
        p.connect(agent).unwrap();
        assert!(p.connected(agent), "{agent:?}");
        if !agent.takes_skill_by_hand() {
            assert!(p.install_skill(agent).unwrap().starts_with(&p.home));
            assert!(p.has_skill(agent), "{agent:?}");
            // Setting Antigravity up is not itself a sign that it is installed.
            assert!(p.found(agent) || agent == Agent::Antigravity, "{agent:?}");
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn what_is_already_there_is_kept() {
    let (root, p) = places("keep");
    let json = p.home.join(".cursor/mcp.json");
    let toml = p.home.join(".codex/config.toml");
    std::fs::create_dir_all(json.parent().unwrap()).unwrap();
    std::fs::create_dir_all(toml.parent().unwrap()).unwrap();
    let before = r#"{"zeta":1,"mcpServers":{"other":{"command":"x"}}}"#;
    std::fs::write(&json, before).unwrap();
    std::fs::write(&toml, "# mine\nmodel = \"m\"\n\n[mcp_servers.other]\ncommand = \"x\"\n").unwrap();

    p.connect(Agent::Cursor).unwrap();
    p.connect(Agent::Codex).unwrap();
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(written["mcpServers"]["other"]["command"], "x");
    assert_eq!(written.as_object().unwrap().keys().next().unwrap(), "zeta", "in the same order");
    let text = std::fs::read_to_string(&toml).unwrap();
    assert!(text.starts_with("# mine\nmodel") && text.contains("[mcp_servers.other]"), "{text}");
    assert!(text.contains("[mcp_servers.markdown]"), "{text}");
    let kept = std::fs::read_to_string(p.home.join(".cursor/mcp.json.before-markdown")).unwrap();
    assert_eq!(kept, before);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn uninstalling_takes_out_only_what_was_put_in() {
    let (root, p) = places("remove");
    let json = p.home.join(".cursor/mcp.json");
    std::fs::create_dir_all(json.parent().unwrap()).unwrap();
    std::fs::write(&json, r#"{"mcpServers":{"other":{"command":"x"}}}"#).unwrap();
    for agent in AGENTS {
        p.connect(agent).unwrap();
        if !agent.takes_skill_by_hand() {
            p.install_skill(agent).unwrap();
        }
    }
    // Someone's own file beside the skill stays.
    let beside = p.home.join(".claude/skills/markdown-editor/notes.md");
    std::fs::write(&beside, "mine").unwrap();
    for agent in AGENTS {
        p.disconnect(agent).unwrap();
        assert!(!p.connected(agent) && !p.has_skill(agent), "{agent:?}");
    }
    assert!(beside.exists() && !p.home.join(".codex/skills").exists());
    assert!(!p.home.join(".cursor/skills/markdown-editor").exists());
    assert!(std::fs::read_to_string(&json).unwrap().contains("\"other\""));

    // An entry pointing at some other copy of the app is not ours to remove.
    p.connect(Agent::Cursor).unwrap();
    let elsewhere = Places { program: r"D:\other\markdown.exe".into(), ..p.clone() };
    elsewhere.disconnect(Agent::Cursor).unwrap();
    assert!(p.connected(Agent::Cursor));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone() {
    let (root, p) = places("bad");
    let file = p.home.join(".gemini/settings.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    for text in ["{ // a note\n}", "[1]", r#"{"mcpServers": 3}"#] {
        std::fs::write(&file, text).unwrap();
        assert!(p.connect(Agent::Gemini).is_err(), "{text}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_skill_can_be_saved_to_hand_over() {
    let (root, _) = places("save");
    save_skill(&root.join("a.zip")).unwrap();
    save_skill(&root.join("a.md")).unwrap();
    let zipped = std::fs::File::open(root.join("a.zip")).unwrap();
    let mut zip = zip::ZipArchive::new(zipped).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name().unwrap(), "markdown-editor/SKILL.md");
    assert!(std::fs::read_to_string(root.join("a.md")).unwrap().starts_with("---"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_buttons_set_an_agent_up_and_allow_agents() {
    use markdown::paint::Painter;
    use markdown::settings::Settings;
    use markdown::shell::{Command, Shell, Target};
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (root, p) = places("panel");
    let mut shell = Shell::new(1.0, Settings::default(), std::sync::Arc::new(|| {}));
    let mut painter = Painter::new(1000, 700);
    shell.resize(1000.0, 700.0);
    shell.agent_places = Some(p.clone());
    shell.run(Command::ConnectAgents);
    let mut click = |shell: &mut Shell, target| {
        shell.draw(&mut painter);
        let place = (0..700).step_by(3).flat_map(|y| (0..1000).step_by(3).map(move |x| (x, y)));
        let (x, y) = place
            .map(|(x, y)| (x as f32, y as f32))
            .find(|&(x, y)| shell.target(x, y) == Some(target))
            .unwrap_or_else(|| panic!("{target:?} is not on screen"));
        shell.mouse_moved(x, y);
        shell.mouse_down(false);
        shell.mouse_up();
    };
    click(&mut shell, Target::EnableMcp(Agent::Codex));
    assert!(p.connected(Agent::Codex) && shell.settings.agents);
    click(&mut shell, Target::InstallSkill(Agent::ClaudeCode));
    // Each button is its own, so only the one under the mouse lights up.
    click(&mut shell, Target::SaveSkill(None));
    click(&mut shell, Target::SaveSkill(Some(Agent::ClaudeDesktop)));
    click(&mut shell, Target::AgentInfo(Agent::ClaudeCode));
    assert!(p.has_skill(Agent::ClaudeCode));
    // Typing must not reach the page behind.
    shell.key(&Key::Character("x".into()), Some("x"), ModifiersState::empty());
    assert_eq!(shell.editor().text(), "");
    shell.key(&Key::Named(NamedKey::Escape), None, ModifiersState::empty());
    assert!(!shell.connecting());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn antigravity_is_not_taken_for_gemini_cli() {
    let (root, p) = places("antigravity");
    let old = p.home.join(".gemini/antigravity/mcp_config.json");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, "").unwrap();
    assert!(p.found(Agent::Antigravity) && !p.found(Agent::Gemini));
    p.connect(Agent::Antigravity).unwrap();
    p.install_skill(Agent::Antigravity).unwrap();
    assert!(p.connected(Agent::Antigravity) && p.has_skill(Agent::Antigravity));
    assert!(p.home.join(".gemini/config/mcp_config.json").exists());
    assert!(std::fs::read_to_string(old).unwrap().contains("--mcp"));
    assert!(p.short(&p.home.join(".gemini")).starts_with("~"));
    let _ = std::fs::remove_dir_all(root);
}
