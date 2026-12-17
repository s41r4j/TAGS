//! The native app: one window with a system web view that renders the interface. The page
//! talks to Rust over a private `tags://` scheme handled in-process, so nothing listens on
//! a network port. Closing the window keeps indexing in the background (macOS: click the
//! Dock icon to bring it back); Quit stops everything.
use crate::{
    api::{self, Req},
    worker::State,
};
use anyhow::Result;
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    sync::{atomic::Ordering, mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{
    http::{header, Request, Response},
    WebViewBuilder,
};

#[derive(Debug)]
pub enum UserEvent {
    Show,
    Quit,
    Exit,
    Ipc(String),
    Menu(muda::MenuId),
}

// WebView2 (Windows) serves custom schemes as http://<scheme>.localhost; WebKit on macOS and
// Linux serves them as <scheme>://.
#[cfg(windows)]
const START: &str = "http://tags.localhost/";
#[cfg(not(windows))]
const START: &str = "tags://localhost/";

/// A small pool so slow requests (a large preview, a video range) never block the window.
fn pool(n: usize) -> mpsc::Sender<Box<dyn FnOnce() + Send>> {
    let (tx, rx) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..n {
        let rx = rx.clone();
        thread::spawn(move || loop {
            let job = rx.lock().unwrap().recv();
            match job {
                Ok(f) => f(),
                Err(_) => break,
            }
        });
    }
    tx
}

fn to_response(r: api::Resp) -> Response<Cow<'static, [u8]>> {
    let mut b = Response::builder()
        .status(r.status)
        .header(header::CONTENT_TYPE, r.kind)
        .header(header::CACHE_CONTROL, r.cache)
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Content-Security-Policy", api::CSP);
    for (k, v) in r.headers {
        b = b.header(k, v);
    }
    b.body(Cow::Owned(r.body)).unwrap_or_else(|_| {
        Response::builder()
            .status(500)
            .body(Cow::Borrowed(&b""[..]))
            .unwrap()
    })
}

fn menu() -> (muda::Menu, Vec<(muda::MenuId, &'static str)>) {
    use muda::{accelerator::Accelerator, AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
    let item = |id: &str, label: &str, key: Option<&str>| {
        MenuItem::with_id(id, label, true, key.and_then(|k| k.parse::<Accelerator>().ok()))
    };
    let settings = item("settings", "Settings…", Some("CmdOrCtrl+Comma"));
    let search = item("search", "Search", Some("CmdOrCtrl+F"));
    let queue = item("queue", "Indexing Queue", Some("CmdOrCtrl+J"));
    let scan = item("scan", "Scan Folders Now", Some("CmdOrCtrl+Shift+R"));
    let add = item("add", "Add Folder…", Some("CmdOrCtrl+O"));
    let library = item("library", "Library", Some("CmdOrCtrl+1"));
    let people = item("people", "People", Some("CmdOrCtrl+2"));
    let events = item("events", "Events", Some("CmdOrCtrl+3"));
    let quit = item("quit", "Quit Tags", Some("CmdOrCtrl+Q"));
    // Undo goes to the page: it takes back library edits (tags, merges), or text edits while typing.
    let undo = item("undo", "Undo", Some("CmdOrCtrl+Z"));
    let redo = item("redo", "Redo", Some("CmdOrCtrl+Shift+Z"));
    let close = item("close", "Close Window", Some("CmdOrCtrl+W"));
    let about = PredefinedMenuItem::about(
        Some("About Tags"),
        Some(AboutMetadata {
            name: Some("Tags".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            comments: Some("A private, on-device library for your photos and videos.".into()),
            ..Default::default()
        }),
    );
    let m = Menu::new();
    let sep = PredefinedMenuItem::separator;
    let app = Submenu::with_items(
        "Tags",
        true,
        &[
            &about,
            &sep(),
            &settings,
            &sep(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &sep(),
            &quit,
        ],
    )
    .unwrap();
    let file = Submenu::with_items("File", true, &[&add, &scan, &sep(), &close]).unwrap();
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &undo,
            &redo,
            &sep(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
            &sep(),
            &search,
        ],
    )
    .unwrap();
    let view = Submenu::with_items(
        "View",
        true,
        &[&library, &people, &events, &sep(), &queue, &sep(), &PredefinedMenuItem::fullscreen(None)],
    )
    .unwrap();
    let window = Submenu::with_items(
        "Window",
        true,
        &[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::maximize(None)],
    )
    .unwrap();
    let _ = m.append_items(&[&app, &file, &edit, &view, &window]);
    #[cfg(target_os = "macos")]
    window.set_as_windows_menu_for_nsapp();
    let ids = vec![
        (settings.id().clone(), "settings"),
        (undo.id().clone(), "undo"),
        (redo.id().clone(), "redo"),
        (search.id().clone(), "search"),
        (queue.id().clone(), "queue"),
        (scan.id().clone(), "scan"),
        (add.id().clone(), "add"),
        (library.id().clone(), "library"),
        (people.id().clone(), "people"),
        (events.id().clone(), "events"),
        (quit.id().clone(), "quit"),
        (close.id().clone(), "close"),
    ];
    (m, ids)
}

/// The app icon for the title bar and taskbar (macOS takes it from the app bundle).
fn window_icon() -> Option<tao::window::Icon> {
    let im = image::load_from_memory(include_bytes!("../packaging/icon-256.png")).ok()?.to_rgba8();
    let (w, h) = im.dimensions();
    tao::window::Icon::from_rgba(im.into_raw(), w, h).ok()
}
/// Run the window on the main thread until the user quits.
pub fn run(state: Arc<State>, hidden: bool, show_requests: mpsc::Receiver<()>) -> Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // The menu bar is a Mac convention; on Windows and Linux the page handles the same
    // shortcuts with Ctrl (ui/app.js), under the system's own title bar.
    let (menu, ids) = menu();
    #[cfg(target_os = "macos")]
    menu.init_for_nsapp();
    #[cfg(not(target_os = "macos"))]
    let _ = &menu;
    {
        let p = Mutex::new(proxy.clone());
        muda::MenuEvent::set_event_handler(Some(move |e: muda::MenuEvent| {
            let _ = p.lock().unwrap().send_event(UserEvent::Menu(e.id));
        }));
    }
    {
        // A second launch asks this one to show its window.
        let p = proxy.clone();
        thread::spawn(move || {
            while show_requests.recv().is_ok() {
                let _ = p.send_event(UserEvent::Show);
            }
        });
    }
    {
        let p = Mutex::new(proxy.clone());
        let _ = state.on_quit.set(Box::new(move || {
            let _ = p.lock().unwrap().send_event(UserEvent::Quit);
        }));
    }

    #[allow(unused_mut)] // changed on macOS only
    let mut wb = WindowBuilder::new()
        .with_title("Tags")
        .with_inner_size(LogicalSize::new(1360.0, 880.0))
        .with_min_inner_size(LogicalSize::new(820.0, 560.0))
        .with_theme(Some(tao::window::Theme::Dark))
        .with_window_icon(window_icon())
        .with_visible(false);
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::WindowBuilderExtMacOS;
        wb = wb
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_fullsize_content_view(true)
            .with_traffic_light_inset(tao::dpi::LogicalPosition::new(20.0, 22.0));
    }
    let window = wb.build(&event_loop)?;

    let jobs = Mutex::new(pool(6));
    let st = state.clone();
    let ipc_proxy = proxy.clone();
    let builder = WebViewBuilder::new()
        .with_url(START)
        .with_background_color((17, 17, 17, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_accept_first_mouse(true)
        .with_back_forward_navigation_gestures(false)
        .with_navigation_handler(|url| {
            url.starts_with("tags://") || url.starts_with("http://tags.localhost")
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req: Request<String>| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.into_body()));
        })
        .with_asynchronous_custom_protocol("tags".into(), move |_id, req, responder| {
            let st = st.clone();
            let job = Box::new(move || {
                let uri = req.uri().to_string();
                let url = url::Url::parse(&uri)
                    .or_else(|_| url::Url::parse(&format!("tags://localhost{}", req.uri().path())));
                let resp = match url {
                    Ok(url) => api::handle(
                        &st,
                        Req {
                            method: req.method().as_str().to_string(),
                            url,
                            range: req
                                .headers()
                                .get(header::RANGE)
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string),
                            body: req.body().clone(),
                        },
                    ),
                    Err(_) => api::Resp::new(400, "text/plain", b"Bad URL".to_vec()),
                };
                responder.respond(to_response(resp));
            });
            let _ = jobs.lock().unwrap().send(job);
        });
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().unwrap())?
    };
    if !hidden {
        window.set_visible(true);
        window.set_focus();
        let _ = webview.focus();
    }

    let reply = |webview: &wry::WebView, id: &Value, v: Value| {
        let _ = webview.evaluate_script(&format!(
            "window.__native && window.__native({},{})",
            id,
            v
        ));
    };
    let nav = |webview: &wry::WebView, what: &str| {
        let _ = webview.evaluate_script(&format!(
            "window.tagsCommand && window.tagsCommand({})",
            json!(what)
        ));
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        crate::update::WINDOW_SHOWN.store(window.is_visible(), Ordering::Relaxed);
        // Keyboard focus goes to the page, so shortcuts like Escape reach it.
        let show = |w: &tao::window::Window| {
            w.set_visible(true);
            w.set_minimized(false);
            w.set_focus();
            let _ = webview.focus();
        };
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if cfg!(target_os = "macos") {
                    window.set_visible(false);
                } else {
                    let _ = proxy.send_event(UserEvent::Quit);
                }
            }
            #[cfg(target_os = "macos")]
            Event::Reopen { .. } => show(&window),
            Event::UserEvent(UserEvent::Show) => show(&window),
            Event::UserEvent(UserEvent::Quit) => {
                // Let the worker finish its current step, then leave.
                state.stopping.store(true, Ordering::Relaxed);
                window.set_visible(false);
                let st = state.clone();
                let p = proxy.clone();
                thread::spawn(move || {
                    for _ in 0..30 {
                        if st.finished.load(Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    let _ = p.send_event(UserEvent::Exit);
                });
            }
            Event::UserEvent(UserEvent::Exit) => {
                // A downloaded update goes in now, once Tags has gone.
                crate::update::install_on_exit(&state.data);
                *control_flow = ControlFlow::Exit
            }
            Event::UserEvent(UserEvent::Menu(id)) => {
                let Some((_, what)) = ids.iter().find(|(i, _)| *i == id) else {
                    return;
                };
                match *what {
                    "quit" => {
                        let _ = proxy.send_event(UserEvent::Quit);
                    }
                    "close" => window.set_visible(false),
                    other => {
                        show(&window);
                        nav(&webview, other);
                    }
                }
            }
            Event::UserEvent(UserEvent::Ipc(msg)) => {
                let v: Value = serde_json::from_str(&msg).unwrap_or_default();
                let id = v["id"].clone();
                match v["cmd"].as_str().unwrap_or("") {
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "zoom" => window.set_maximized(!window.is_maximized()),
                    "pick-folder" => {
                        let mut d = rfd::FileDialog::new().set_title(
                            v["title"].as_str().unwrap_or("Choose a folder"),
                        );
                        if let Some(home) = directories::UserDirs::new() {
                            d = d.set_directory(
                                home.picture_dir().unwrap_or(home.home_dir()),
                            );
                        }
                        let picked = d.set_parent(&window).pick_folder();
                        reply(&webview, &id, json!(picked.map(|p| p.to_string_lossy().to_string())));
                    }
                    "pick-save" => {
                        // "Save as…": the chosen path is kept here for the next save only.
                        let mut d = rfd::FileDialog::new()
                            .set_title(v["title"].as_str().unwrap_or("Save a copy"))
                            .set_file_name(v["name"].as_str().unwrap_or("Picture.jpg"));
                        if let Some(dir) = v["dir"].as_str().map(std::path::PathBuf::from).filter(|d| d.is_dir()) {
                            d = d.set_directory(dir);
                        } else if let Some(home) = directories::UserDirs::new() {
                            d = d.set_directory(home.picture_dir().unwrap_or(home.home_dir()));
                        }
                        let ext = v["ext"].as_str().unwrap_or("jpg");
                        d = d.add_filter(match ext { "png" => "PNG picture", "mp4" => "MP4 video", _ => "JPEG picture" }, &[ext]);
                        let picked = d.set_parent(&window).save_file();
                        if let Ok(mut g) = crate::tools::SAVE_AS.lock() {
                            *g = picked.clone();
                        }
                        reply(&webview, &id, json!(picked.map(|p| p.to_string_lossy().to_string())));
                    }
                    "quit" => {
                        let _ = proxy.send_event(UserEvent::Quit);
                    }
                    // Release notes, the website and the Sponsor page, in the browser. Only
                    // this project's own pages.
                    "open-url" => {
                        let ours = |u: &str| {
                            ["https://github.com/s41r4j/TAGS/", "https://s41r4j.github.io/TAGS/"].iter().any(|p| u.starts_with(p))
                                || ["https://github.com/s41r4j/TAGS", "https://github.com/sponsors/s41r4j"].contains(&u)
                        };
                        if let Some(u) = v["url"].as_str().filter(|u| ours(u) && !u.contains(['"', ' ', '\\'])) {
                            let _ = if cfg!(target_os = "macos") {
                                std::process::Command::new("open").arg(u).spawn()
                            } else if cfg!(windows) {
                                crate::config::command("explorer").arg(u).spawn()
                            } else {
                                std::process::Command::new("xdg-open").arg(u).spawn()
                            };
                        }
                        reply(&webview, &id, Value::Null);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    });
}
