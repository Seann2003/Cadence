//! Main-thread macOS test. Only linked with cfg(test), never in Cadence.app.
use super::*;
use std::{
    sync::mpsc::sync_channel,
    thread,
    time::{Duration, Instant},
};

#[path = "resource_qa.rs"]
mod resources;

fn resource_dir() -> Option<PathBuf> {
    std::env::var_os("CADENCE_RESOURCE_QA").map(PathBuf::from)
}

struct Scenario {
    dir: Mutex<Option<tempfile::TempDir>>,
    id: String,
}

pub fn context(mut ctx: tauri::Context<tauri::Wry>) -> tauri::Context<tauri::Wry> {
    let config = ctx.config_mut();
    config.identifier = "local.cadence.lifecycle".into();
    config.app.windows[0].visible = false;
    config.app.windows[0].focus = false;
    config.app.windows[0].incognito = true;
    ctx
}

pub fn setup(app: &mut tauri::App) -> Desktop {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let mut state = Desktop::open(root.join("app")).unwrap();
    state.providers.get_mut().unwrap().insert(
        "codex",
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py")),
    );
    state
        .providers
        .get_mut()
        .unwrap()
        .insert("claude", Err("Disabled for lifecycle test".into()));
    let repo = projects::test_repository(&root);
    register(&state, &repo).unwrap();
    if resource_dir().is_some() {
        resources::seed(&state, &repo);
    }
    let id = prepare_task(
        &state,
        NewTask {
            repo,
            id: Uuid::new_v4().to_string(),
            title: "Lifecycle test".into(),
            budget: 0,
            provider: "codex".into(),
            mode: None,
        },
    )
    .unwrap();
    app.manage(Scenario {
        dir: Mutex::new(Some(dir)),
        id,
    });
    state
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "Timed out waiting for {what}"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

// Inspect only the test WebView. No Accessibility permission or synthetic system input.
fn web(app: &AppHandle, js: &str) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    let (tx, rx) = sync_channel(1);
    window
        .eval_with_callback(js, move |result| {
            let _ = tx.send(result);
        })
        .unwrap();
    // Wry queues scripts without their callbacks until the first navigation.
    rx.recv_timeout(Duration::from_secs(3)).as_deref() == Ok("true")
}

fn pending(app: &AppHandle, id: &str) -> String {
    let state = app.state::<Shared>();
    let live = state.live.lock().unwrap();
    let requests = &live[id].requests;
    assert_eq!(requests.len(), 1);
    requests[0].key.clone()
}

// The cfg(test) command probes the AppKit target but cannot start Dictation.
fn check_dictation(app: &AppHandle) {
    assert!(web(
        app,
        r#"(() => {document.querySelector('button[aria-label="Record prompt"]').click();return true})()"#
    ));
    until("macOS Dictation fallback", || {
        web(app, "!!document.querySelector('.voicePreview .accent')")
    });
    let click = r#"(() => {
        const editor = document.querySelector('textarea');
        const mic = document.querySelector('.voicePreview .accent');
        if (!editor || !mic || mic.disabled) return false;
        editor.setSelectionRange(2, 5);
        mic.focus();
        mic.click();
        return true;
    })()"#;
    assert!(web(app, click));
    let preserved = r#"(() => {
        const editor = document.querySelector('textarea');
        const alert = document.querySelector('.error[role="alert"]');
        return alert?.textContent.includes('macOS Dictation shortcut')
            && document.activeElement === editor && editor.value === 'unsent draft'
            && editor.selectionStart === 2 && editor.selectionEnd === 5;
    })()"#;
    until("Dictation fallback with draft and selection intact", || {
        web(app, preserved)
    });
    let dismiss = r#"(() => {
        document.querySelector('.error button[aria-label="Dismiss"]').click();
        return true;
    })()"#;
    assert!(web(app, dismiss));
    println!(
        "PASS: native Dictation command and shortcut fallback preserved draft, focus and selection"
    );
}

fn exercise(app: &AppHandle) {
    let id = &app.state::<Scenario>().id;
    let state = app.state::<Shared>();
    let one = "document.querySelectorAll('.request .actions button').length === 2 && document.querySelector('.request').textContent.includes('echo test')";
    let close = || {
        app.get_webview_window("main").unwrap().close().unwrap();
        until("window destruction", || {
            app.get_webview_window("main").is_none()
        });
        let title = app
            .tray_by_id("cadence")
            .unwrap()
            .with_inner_tray_icon(|icon| {
                let mtm = objc2::MainThreadMarker::new().unwrap();
                icon.ns_status_item()?
                    .button(mtm)
                    .map(|b| b.title().to_string())
            })
            .unwrap();
        assert_eq!(title.as_deref(), Some("!"));
        assert!(state.busy());
    };
    let launch = |goal: &str| {
        run_task(
            app.state(),
            app.clone(),
            id.clone(),
            Uuid::new_v4().to_string(),
            goal.into(),
            None,
            None,
            Some(goal == "activity"),
            None,
            None,
        )
        .unwrap();
    };
    let start = |goal: &str| {
        launch(goal);
        until("one approval in WebKit", || web(app, one));
        pending(app, id)
    };
    // Wait for WebKit to mount its change listener before issuing the first turn.
    until("initial composer", || {
        web(app, "document.querySelector('textarea') !== null && document.querySelector('.workflowPicker')?.dataset.value === 'Build'")
    });
    if let Some(dir) = resource_dir() {
        return resources::run(app, id, start, &dir);
    }
    // Exercise the actual WebKit menu and IPC without sending a provider turn.
    for (label, expected) in [("Auto", "auto"), ("Use project default", "supervised")] {
        assert!(web(
            app,
            "(() => {document.querySelector('.footMode').click(); return true})()"
        ));
        until("all chat permission choices", || {
            web(app,
            "document.querySelectorAll('.dropdownPanel[data-open] [role=option]').length === 5 && document.querySelector('.dropdownPanel').textContent.includes('Full access')")
        });
        assert!(web(
            app,
            &format!(
                r#"(() => {{
            const item = [...document.querySelectorAll('.dropdownPanel[data-open] [role=option]')]
              .find(el => el.textContent.startsWith('{label}'));
            item.dispatchEvent(new PointerEvent('pointerdown', {{bubbles:true,pointerType:'mouse'}}));
            item.click();
            return true;
        }})()"#
            )
        ));
        until(&format!("saved {expected} permissions"), || {
            state.task(id).unwrap().mode == expected && web(app, "document.querySelector('.footMode').getAttribute('aria-expanded') === 'false' && !document.querySelector('.footMode').disabled")
        });
    }
    assert!(state.task(id).unwrap().mode_override.is_none());
    println!("PASS: native permission menu selected Auto and restored the project default");
    // Exercise the real IPC with a disposable worktree. Never run a bypass turn.
    assert!(task_mode(app.state(), id.clone(), Some("dangerous".into()), None).is_err());
    assert_eq!(state.task(id).unwrap().mode, "supervised");
    fs::write(
        state.trees.join(id).join("retry.txt"),
        "review this change\n",
    )
    .unwrap();
    until("Git controls", || {
        web(app, "!!document.querySelector('.gitDock > button')")
    });
    assert!(web(
        app,
        "(() => {document.querySelector('.gitDock > button').click(); return true})()"
    ));
    until("Git preview in WebKit", || {
        web(app,
        "document.querySelector('.repository .code')?.textContent.includes('+review this change') === true")
    });
    assert!(web(
        app,
        r#"(() => {document.querySelector('dialog button[aria-label="Close"]').click();return true})()"#
    ));
    until("composer after Git preview", || {
        web(app, "!document.querySelector('dialog')")
    });
    println!(
        "PASS: native Git preview included a new task file and unconfirmed bypass was rejected"
    );
    until("changes enabled", || {
        web(
            app,
            "document.querySelector('button.changes')?.disabled === false",
        )
    });
    assert!(web(
        app,
        "(() => {document.querySelector('button.changes').click();return true})()"
    ));
    until("run checks", || {
        web(
            app,
            r#"(() => {
        const button=Array.from(document.querySelectorAll('.reviewActions button')).find(b=>b.textContent.includes('Run checks'));
        if(!button || button.disabled) return false;
        button.click();return true;
    })()"#,
        )
    });
    until("local check disabled before approval", || {
        web(app,"!!document.querySelector('dialog .engineering textarea') && document.querySelector('dialog .engineering button.primary')?.disabled===true")
    });
    assert!(web(
        app,
        r#"(() => {
        const el=document.querySelector('dialog .engineering textarea');
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(el,'grep -q "review this change" retry.txt && test ! -e .git');
        el.dispatchEvent(new Event('input',{bubbles:true}));
        return true;
    })()"#
    ));
    assert!(web(app,"(() => {document.querySelector('dialog .engineering input[type=checkbox]').click();return true})()"));
    until("approved command", || {
        web(
            app,
            "document.querySelector('dialog .engineering button.primary')?.disabled===false",
        )
    });
    assert!(web(app,"(() => {document.querySelector('dialog .engineering button.primary').click();return true})()"));
    until("local receipt in WebKit", || {
        !state.busy()
            && web(
                app,
                "document.body.textContent.includes('Local checks · Passed')",
            )
    });
    assert!(!state.task(id).unwrap().has_thread);
    println!(
        "PASS: native single-use check approval, disposable merge and receipt without a provider"
    );
    let key = start("activity");
    draft(app.state(), id.clone(), "unsent draft".into()).unwrap();
    close();
    assert_eq!(pending(app, id), key);
    let handle = app.clone();
    app.run_on_main_thread(move || tray_action(&handle, "open"))
        .unwrap();
    until("restored approval and draft", || {
        web(app, one)
            && web(
                app,
                "document.querySelector('textarea')?.value === 'unsent draft'",
            )
    });
    check_dictation(app);
    until("agent activity after reopen", || {
        web(
            app,
            r#"(() => {
            const button = document.querySelector('.agentDock > button');
            if (!button?.textContent.includes('2 agents')) return false;
            if (button.getAttribute('aria-expanded') === 'false') button.click();
            const child = document.querySelectorAll('#agent-report .agentRow button')[1];
            if (!child?.textContent.includes('Ada')) return false;
            if (child.getAttribute('aria-expanded') === 'false') child.click();
            const details = document.querySelector('#agent-report .agentRow section')?.textContent;
            return !!details?.includes('parser.rs') && details.includes('Code checked');
        })()"#,
        )
    });
    println!("PASS: WebKit restored the subagent activity, file and result");
    assert_eq!(pending(app, id), key);
    assert!(web(app, "(() => { const b = document.querySelector('.request .actions button'); if (b?.textContent.trim() !== 'Deny') return false; b.click(); return true; })()"));
    until("finish with window open", || {
        !state.busy() && state.task(id).unwrap().status == "Finished"
    });
    assert!(respond(app.state(), id.clone(), key.clone(), true).is_err());
    // Wait for the completed snapshot, not the transient Running state
    // between an approval response and the prior turn's completion.
    until("finished turn rendered", || {
        web(app, "document.querySelector('.request') === null && document.querySelector('header .tag')?.textContent.includes('Finished')")
    });
    println!("PASS: pending approval and draft survived window destruction, tray reopen and one WebKit response");
    launch("steer");
    until("steering composer", || {
        web(app, "!!document.querySelector('.steerAction') && document.querySelector('.liveAnswer')?.textContent === 'Live progress'")
    });
    assert!(web(
        app,
        r#"(() => {
        const el = document.querySelector('.composer textarea');
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(el,'check tests');
        el.dispatchEvent(new Event('input',{bubbles:true}));
        return true;
    })()"#
    ));
    until("steer enabled", || {
        web(
            app,
            "document.querySelector('.steerAction')?.disabled === false",
        )
    });
    assert!(web(
        app,
        "(() => { document.querySelector('.steerAction').click(); return true })()"
    ));
    until("steer confirmation", || {
        web(
            app,
            "document.querySelector('dialog button.primary')?.textContent === 'Steer Codex'",
        )
    });
    assert!(web(
        app,
        "(() => { document.querySelector('dialog button.primary').click(); return true })()"
    ));
    until("steer receipt and compaction", || {
        !state.busy()
            && web(
                app,
                r#"document.querySelector('.updateState')?.textContent.includes('Provider accepted')
          && document.querySelector('.compacted')?.textContent.includes('Context compacted')
          && document.querySelector('.composer textarea')?.value === ''"#,
            )
    });
    println!("PASS: native steer confirmation, provider receipt and compaction divider");
    let next = start("decline");
    assert_eq!(state.task(id).unwrap().agent_count, 1);
    assert_ne!(key, next);
    assert!(respond(app.state(), id.clone(), key, true).is_err());
    close();
    respond(app.state(), id.clone(), next, false).unwrap();
    // The real run completion callback must now exit the app on its own.
}

pub fn start(app: AppHandle) {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(if resource_dir().is_some() {
            240
        } else {
            65
        }));
        eprintln!("Native lifecycle test did not exit");
        std::process::exit(1);
    });
    thread::spawn(move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exercise(&app))).is_err() {
            if let Some(window) = app.get_webview_window("main") {
                let (tx, rx) = sync_channel(1);
                let _ = window.eval_with_callback(
                    "[document.readyState, document.body?.textContent?.slice(0, 800), document.activeElement?.tagName, document.scripts[0]?.src]",
                    move |result| { let _ = tx.send(result); }
                );
                eprintln!(
                    "Lifecycle WebKit state: {:?}",
                    rx.recv_timeout(Duration::from_secs(2))
                );
            }
            drop(app.state::<Scenario>().dir.lock().unwrap().take());
            std::process::exit(1);
        }
    });
}

pub fn verify_exit(app: &AppHandle) {
    let scenario = app.state::<Scenario>();
    let state = app.state::<Shared>();
    assert!(!state.busy());
    if resource_dir().is_some() {
        assert_eq!(state.task(&scenario.id).unwrap().status, "Stopped");
        drop(scenario.dir.lock().unwrap().take());
        println!("PASS: 100 switches, 600 messages and 10 process groups stopped");
        return;
    }
    assert!(app.get_webview_window("main").is_none());
    assert_eq!(state.task(&scenario.id).unwrap().status, "Finished");
    let db = state.db.lock().unwrap();
    let rows = db.messages(&scenario.id, None).unwrap();
    assert_eq!(
        rows.iter()
            .filter(|m| m.role == "assistant" && m.body == "decline")
            .count(),
        2
    );
    let dir = scenario.dir.lock().unwrap().take().unwrap();
    assert!(dir.path().join("app/cadence.sqlite").exists());
    println!("PASS: both results persisted and closed app exited automatically");
}
