// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn reviewed_web_navigation_paints_the_video_poster_on_its_first_frame() {
    use blueice_ipc::{ClientMessage, ServerMessage};

    let _guard = core_process_test_guard();
    let gatekeeper = clearing_gatekeeper("poster-gk");
    let (address, server) = serve_html_once(
        "<body style='margin:0'><video style='display:block;width:40px;height:20px' \
         poster='data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22%20width=%2220%22%20height=%2210%22%3E%3Crect%20width=%2220%22%20height=%2210%22%20fill=%22red%22/%3E%3C/svg%3E'></video>",
    );
    let socket = unique_socket_path("poster");
    let frames = std::env::temp_dir().join(format!("bi-poster-frames-{}", std::process::id()));
    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .arg("--socket")
        .arg(&socket)
        .arg("--frame-dir")
        .arg(&frames)
        .arg("--gatekeeper-socket")
        .arg(&gatekeeper)
        .args(["--width", "120", "--height", "80"])
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&socket, Duration::from_secs(10)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let url = format!("http://{address}/");
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Navigate { url: url.clone() })
        .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::Navigated { url }
    );
    let ServerMessage::FrameReady { shm_path, .. } =
        blueice_ipc::read_server_message(&mut stream).unwrap()
    else {
        panic!("expected the first frame");
    };
    let pixels = std::fs::read(shm_path).unwrap();
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    server.join().unwrap();
    std::fs::remove_file(gatekeeper).unwrap();
    let center = (120 * 10 + 20) * 4;
    assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 255]);
}

#[test]
fn a_slow_script_does_not_delay_requesting_the_pages_image() {
    use blueice_ipc::{ClientMessage, ServerMessage};

    let _guard = core_process_test_guard();
    let gatekeeper = clearing_gatekeeper("parallel-assets-gk");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut page, _) = listener.accept().unwrap();
        assert!(page.read(&mut [0; 4096]).unwrap() > 0);
        let html = "<script src='/startup.js'></script><img src='/picture.png'>";
        write!(page, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).unwrap();
        drop(page);
        let (mut first, _) = listener.accept().unwrap();
        let request_path = |stream: &mut std::net::TcpStream| {
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = [0; 4096];
            let read = stream.read(&mut bytes).unwrap();
            std::str::from_utf8(&bytes[..read])
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .to_string()
        };
        let first_path = request_path(&mut first);
        listener.set_nonblocking(true).unwrap();
        let wait_for_asset = |delay: Duration| {
            let deadline = Instant::now() + delay;
            loop {
                match listener.accept() {
                    Ok((stream, _)) => return Some(stream),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if Instant::now() >= deadline {
                            return None;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("{error}"),
                }
            }
        };
        let second = wait_for_asset(Duration::from_millis(1200));
        let overlapped = second.is_some();
        const MISSING: &[u8] =
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        first.write_all(MISSING).unwrap();
        let mut second = second
            .or_else(|| wait_for_asset(Duration::from_secs(5)))
            .unwrap();
        let second_path = request_path(&mut second);
        second.write_all(MISSING).unwrap();
        let mut paths = [first_path, second_path];
        paths.sort();
        assert_eq!(paths, ["/picture.png", "/startup.js"]);
        overlapped
    });
    let socket = unique_socket_path("parallel-assets");
    let frames = std::env::temp_dir().join(format!("bi-parallel-assets-{}", std::process::id()));
    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .arg("--web-scripts")
        .arg("--socket")
        .arg(&socket)
        .arg("--frame-dir")
        .arg(&frames)
        .arg("--gatekeeper-socket")
        .arg(&gatekeeper)
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&socket, Duration::from_secs(10)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(12)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Navigate { url: url.clone() })
        .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::Navigated { url }
    );
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    std::fs::remove_file(gatekeeper).unwrap();
    assert!(
        server.join().unwrap(),
        "the second asset request waited for the first response"
    );
}

#[test]
fn native_link_paints_the_destination_and_each_ready_image_while_other_images_load() {
    use blueice_ipc::{ClientMessage, ServerMessage};

    let _guard = core_process_test_guard();
    let gatekeeper = clearing_gatekeeper("progressive-link-gk");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (release_image, image_release) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let mut image_release = Some(image_release);
        let mut delayed = None;
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let count = stream.read(&mut request).unwrap();
            let line = std::str::from_utf8(&request[..count]).unwrap();
            let path = line.split_whitespace().nth(1).unwrap();
            let (content_type, body) = match path {
                "/" => ("text/html", "<body style='margin:0'><a href='/target'>Visit</a>"),
                "/target" => ("text/html", "<html style='background:blue'><body style='margin:0'><img style='display:block' src='/fast.svg' width='20' height='20'><img style='display:block' src='/slow.svg' width='20' height='20'><button id='action'>Activate</button><p id='load'>Loading</p><script>const button = document.getElementById('action'); window.addEventListener('load', () => document.getElementById('load').textContent = 'Loaded'); button.addEventListener('click', () => button.textContent = document.readyState);</script>"),
                "/fast.svg" => ("image/svg+xml", "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><rect width='20' height='20' fill='red'/></svg>"),
                "/slow.svg" => ("image/svg+xml", "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'><rect width='20' height='20' fill='lime'/></svg>"),
                other => panic!("unexpected request: {other}"),
            };
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            if path == "/slow.svg" {
                let release = image_release.take().unwrap();
                delayed = Some(thread::spawn(move || {
                    release.recv_timeout(Duration::from_secs(8)).unwrap();
                    stream.write_all(response.as_bytes()).unwrap();
                }));
            } else {
                stream.write_all(response.as_bytes()).unwrap();
            }
        }
        delayed.unwrap().join().unwrap();
    });
    let socket = unique_socket_path("progressive-link");
    let frames = std::env::temp_dir().join(format!("bi-progressive-link-{}", std::process::id()));
    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .arg("--socket")
        .arg(&socket)
        .arg("--frame-dir")
        .arg(&frames)
        .arg("--gatekeeper-socket")
        .arg(&gatekeeper)
        .args([
            "--width",
            "120",
            "--height",
            "80",
            "--web-scripts",
            "--async-scripts",
            "--script-process",
        ])
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&socket, Duration::from_secs(10)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let send = |stream: &mut UnixStream, id, message| {
        blueice_ipc::write_client_message_with_id(stream, Some(id), &message).unwrap();
    };
    let next_reply = |stream: &mut UnixStream, id| loop {
        let (reply_id, message) = blueice_ipc::read_server_message_with_id(stream).unwrap();
        if reply_id == Some(id) {
            break message;
        }
    };
    send(
        &mut stream,
        90,
        ClientMessage::Navigate {
            url: format!("{origin}/"),
        },
    );
    assert!(matches!(
        next_reply(&mut stream, 90),
        ServerMessage::Navigated { .. }
    ));
    assert!(matches!(
        next_reply(&mut stream, 90),
        ServerMessage::FrameReady { .. }
    ));
    send(&mut stream, 91, ClientMessage::GetTextInputState);
    let ServerMessage::TextInputState(input) = next_reply(&mut stream, 91) else {
        panic!("expected the source document input state");
    };
    send(
        &mut stream,
        92,
        ClientMessage::NativeActivate {
            context: input.context(),
            gesture: 42,
            x: 10.0,
            y: 8.0,
        },
    );
    let target = format!("{origin}/target");
    assert!(matches!(
        next_reply(&mut stream, 92),
        ServerMessage::NativeActivationCompleted { gesture: 42, .. }
    ));
    assert_eq!(
        next_reply(&mut stream, 92),
        ServerMessage::NavigationStarted {
            url: target.clone(),
            method: "GET".into()
        }
    );
    assert_eq!(
        next_reply(&mut stream, 92),
        ServerMessage::Navigated { url: target }
    );
    let ServerMessage::FrameReady { shm_path, .. } = next_reply(&mut stream, 92) else {
        panic!("expected the destination's first frame before the image is released");
    };
    let first = std::fs::read(shm_path).unwrap();
    let inside = (120 * 10 + 10) * 4;
    let inside_slow = (120 * 30 + 10) * 4;
    let wait_for_color = |stream: &mut UnixStream, pixel: usize, expected| loop {
        if let ServerMessage::FrameReady { shm_path, .. } =
            blueice_ipc::read_server_message(stream).unwrap()
        {
            let pixels = std::fs::read(shm_path).unwrap();
            if pixels[pixel..pixel + 4] == expected {
                break pixels;
            }
        }
    };
    let preview = if first[inside..inside + 4] == [255, 0, 0, 255] {
        first
    } else {
        wait_for_color(&mut stream, inside, [255, 0, 0, 255])
    };
    assert_ne!(&preview[inside_slow..inside_slow + 4], &[0, 255, 0, 255]);
    send(&mut stream, 93, ClientMessage::GetTextInputState);
    let ServerMessage::TextInputState(input) = next_reply(&mut stream, 93) else {
        panic!("expected the destination's input state");
    };
    send(
        &mut stream,
        94,
        ClientMessage::NativeActivate {
            context: input.context(),
            gesture: 43,
            x: 10.0,
            y: 48.0,
        },
    );
    while !matches!(
        next_reply(&mut stream, 94),
        ServerMessage::NativeActivationCompleted { gesture: 43, .. }
    ) {}
    let before_load = read_tab_dom(&mut stream, 1, 95);
    assert!(before_load.contains("\"interactive\""), "{before_load}");
    assert!(before_load.contains("\"Loading\""), "{before_load}");
    release_image.send(()).unwrap();
    wait_for_color(&mut stream, inside_slow, [0, 255, 0, 255]);
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut request_id = 96;
    loop {
        let dom = read_tab_dom(&mut stream, 1, request_id);
        if dom.contains("\"Loaded\"") {
            break;
        }
        assert!(Instant::now() < deadline, "load was not delivered: {dom}");
        request_id += 1;
        thread::sleep(Duration::from_millis(10));
    }
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    server.join().unwrap();
    std::fs::remove_file(gatekeeper).unwrap();
}

#[test]
fn native_tab_and_pointer_publish_focus_while_reviewed_startup_runs() {
    use blueice_ipc::input::{PageKey, TextInputAction};
    use blueice_ipc::{ClientMessage, ServerMessage};

    let _guard = core_process_test_guard();
    let gatekeeper = clearing_gatekeeper("early-focus-gk");
    let (address, server) = serve_html_once(
        r#"<html style="background:blue"><body style="margin:0">
        <a href="/article" style="display:block;width:100px;height:20px">Link</a>
        <button id="action" style="display:block;width:100px;height:30px">Action</button>
        <script>const until = Date.now() + 1600;
        while (Date.now() < until) {}
        document.documentElement.style.backgroundColor = 'lime';
        document.getElementById('action').addEventListener('click', function (event) {
            event.preventDefault(); this.textContent = 'Handled';
        });</script></body></html>"#,
    );
    let socket = unique_socket_path("early-focus");
    let frames = std::env::temp_dir().join(format!("bi-early-focus-{}", std::process::id()));
    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .arg("--socket")
        .arg(&socket)
        .arg("--frame-dir")
        .arg(&frames)
        .arg("--gatekeeper-socket")
        .arg(&gatekeeper)
        .args([
            "--width",
            "120",
            "--height",
            "80",
            "--web-scripts",
            "--async-scripts",
            "--script-process",
        ])
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&socket, Duration::from_secs(10)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let url = format!("http://{address}/");
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Navigate { url: url.clone() })
        .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::Navigated { url }
    );
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::FrameReady { .. }
    ));
    let send = |stream: &mut UnixStream, id, message: ClientMessage| {
        blueice_ipc::write_client_message_with_id(stream, Some(id), &message).unwrap();
    };
    let next_reply = |stream: &mut UnixStream, id| loop {
        let (reply_id, message) = blueice_ipc::read_server_message_with_id(stream).unwrap();
        if reply_id == Some(id) {
            break message;
        }
    };
    send(&mut stream, 71, ClientMessage::GetTextInputState);
    let ServerMessage::TextInputState(state) = next_reply(&mut stream, 71) else {
        panic!("input state")
    };
    send(
        &mut stream,
        72,
        ClientMessage::TextInput {
            context: state.context(),
            action: TextInputAction::Key {
                key: PageKey::Tab,
                shift: false,
            },
        },
    );
    let ServerMessage::FrameReady { shm_path, .. } = next_reply(&mut stream, 72) else {
        panic!("focus frame")
    };
    let focus_frame = std::fs::read(shm_path).unwrap();
    let ServerMessage::TextInputState(state) = next_reply(&mut stream, 72) else {
        panic!("focus state")
    };
    send(
        &mut stream,
        73,
        ClientMessage::NativeActivate {
            context: state.context(),
            gesture: 42,
            x: 20.0,
            y: 32.0,
        },
    );
    let (reply_id, pointer_frame) = blueice_ipc::read_server_message_with_id(&mut stream).unwrap();
    let ServerMessage::FrameReady { shm_path, .. } = pointer_frame else {
        panic!("pointer focus frame")
    };
    let pointer_frame = std::fs::read(shm_path).unwrap();
    let activation = next_reply(&mut stream, 73);
    let activation = if matches!(activation, ServerMessage::FrameReady { .. }) {
        next_reply(&mut stream, 73)
    } else {
        activation
    };
    let dom = read_tab_dom(&mut stream, 1, 74);
    send(&mut stream, 75, ClientMessage::GetTextInputState);
    let ServerMessage::TextInputState(after_click) = next_reply(&mut stream, 75) else {
        panic!("input after click")
    };
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    server.join().unwrap();
    std::fs::remove_file(gatekeeper).unwrap();

    assert!(state.focused_node.is_some());
    assert_eq!(&focus_frame[..4], &[35, 100, 220, 255]);
    assert_eq!(
        &focus_frame[focus_frame.len() - 4..],
        &[0, 0, 255, 255],
        "Tab should paint while the startup script is still busy"
    );
    assert_eq!(
        reply_id, None,
        "pressed focus paint should precede activation"
    );
    assert_eq!(&pointer_frame[pointer_frame.len() - 4..], &[0, 0, 255, 255]);
    let button_left = (120 * 31) * 4;
    assert_eq!(
        &pointer_frame[button_left..button_left + 4],
        &[35, 100, 220, 255]
    );
    assert_eq!(
        activation,
        ServerMessage::NativeActivationCompleted {
            gesture: 42,
            file_input: None
        }
    );
    assert!(
        dom.lines()
            .any(|line| line.trim_start_matches(['|', ' ']) == "\"Handled\""),
        "{dom}"
    );
    assert_eq!(
        after_click.focused_node, state.focused_node,
        "prevented clicks keep their original focus"
    );
}

#[test]
fn reviewed_web_navigation_paints_before_startup_and_dispatches_pointer_clicks() {
    use blueice_ipc::{ClientMessage, ServerMessage};

    let _guard = core_process_test_guard();
    let gatekeeper = clearing_gatekeeper("web-click-gk");
    let (address, server) = serve_html_once(
        r#"<html style="background:blue"><body style="margin:0">
        <a id="activate" href="/unexpected" style="display:block;width:150px;height:40px">Activate</a>
        <div style="position:absolute;top:0;left:0;width:150px;height:40px;pointer-events:none"><span>Glass</span></div>
        <div style="position:absolute;top:0;left:0;width:150px;height:40px;visibility:hidden">Hidden</div>
        <script>
        document.documentElement.style.backgroundColor = 'lime';
        document.addEventListener('click', event => {
            event.preventDefault();
            if (event.target.id === 'activate' && event.isTrusted &&
                event.clientX === 20 && event.clientY === 20) {
                event.target.textContent = 'Handled';
            }
        }, true);
        </script></body></html>"#,
    );
    let socket_path = unique_socket_path("web-click");
    let frames = std::env::temp_dir().join(format!("bi-web-click-frames-{}", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frames.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper.to_str().unwrap(),
            "--width",
            "200",
            "--height",
            "100",
            "--web-scripts",
            "--async-scripts",
            "--script-process",
        ])
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(15)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();

    let url = format!("http://{address}/");
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Navigate { url: url.clone() })
        .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::Navigated { url },
    );
    let ServerMessage::FrameReady { shm_path, .. } =
        blueice_ipc::read_server_message(&mut stream).unwrap()
    else {
        panic!("the reviewed navigation must publish an initial frame");
    };
    let initial = std::fs::read(shm_path).unwrap();
    blueice_ipc::write_client_message_with_id(
        &mut stream,
        Some(91),
        &ClientMessage::Click { x: 20.0, y: 20.0 },
    )
    .unwrap();
    let after_click = loop {
        let (id, reply) = blueice_ipc::read_server_message_with_id(&mut stream).unwrap();
        if id == Some(91) {
            break reply;
        }
    };
    let dom = read_tab_dom(&mut stream, 1, 92);
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    server.join().unwrap();
    std::fs::remove_file(gatekeeper).unwrap();

    assert_eq!(
        &initial[..4],
        &[0, 0, 255, 255],
        "the first frame precedes startup"
    );
    assert!(
        matches!(after_click, ServerMessage::FrameReady { .. }),
        "{after_click:?}"
    );
    assert!(
        dom.lines()
            .any(|line| line.trim_start_matches(['|', ' ']) == "\"Handled\""),
        "{dom}"
    );
}

#[test]
fn private_page_host_mutates_and_repaints_before_link_navigation() {
    use blueice_ipc::{ClientMessage, NodeAction, ServerMessage};

    let core_socket = unique_socket_path("dom-core");
    let script_socket = unique_socket_path("dom-script");
    let frame_dir = std::env::temp_dir().join(format!("blueice-dom-frames-{}", std::process::id()));
    let gatekeeper = clearing_gatekeeper("dom-gk");
    let child_script_socket = script_socket.clone();
    let (host_socket, token, host) =
        spawn_configured_private_bluejs_host("dom", move |host, token| {
            host.configure_script_dom_capability(
                child_script_socket,
                token.to_owned(),
                false,
                false,
                false,
                true,
            )
            .unwrap();
        });
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let fixture = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        assert!(stream.read(&mut request).unwrap() > 0);
        let body = r#"<a id="link" href="/must-not-navigate">activate</a><p id="status">before</p>
            <script>
                const status = document.getElementById('status');
                const tag = document.createElement('span');
                tag.appendChild(document.createTextNode('added by script'));
                status.appendChild(tag);
                document.getElementById('link').addEventListener('click', event => {
                    status.textContent = 'default prevented';
                    event.preventDefault();
                });
            </script>"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len(),
        )
        .unwrap();
    });

    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            core_socket.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper.to_str().unwrap(),
            "--script-socket",
            script_socket.to_str().unwrap(),
            "--script-session-token",
            &token,
            "--out-of-process-bluejs-socket",
            host_socket.to_str().unwrap(),
            "--out-of-process-bluejs-token",
            &token,
        ])
        .spawn()
        .unwrap();
    let mut stream = connect_with_retry(&core_socket, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Navigate { url: url.clone() })
        .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        ServerMessage::Navigated { url }
    );
    let ServerMessage::FrameReady {
        shm_path: initial, ..
    } = blueice_ipc::read_server_message(&mut stream).unwrap()
    else {
        panic!("expected initial frame");
    };
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::GetDom).unwrap();
    let ServerMessage::Dom(dom) = blueice_ipc::read_server_message(&mut stream).unwrap() else {
        panic!("expected the document after its script ran");
    };
    assert!(dom.contains("added by script"), "{dom}");

    blueice_ipc::write_client_message(&mut stream, &ClientMessage::GetRepresentation).unwrap();
    let ServerMessage::Representation(snapshot) =
        blueice_ipc::read_server_message(&mut stream).unwrap()
    else {
        panic!("expected the link's representation");
    };
    let link = snapshot
        .nodes
        .iter()
        .find(|node| node.name.as_deref() == Some("activate"))
        .unwrap();
    blueice_ipc::write_client_message(
        &mut stream,
        &ClientMessage::ActOn {
            id: link.id,
            action: NodeAction::Click,
        },
    )
    .unwrap();
    let ServerMessage::FrameReady {
        shm_path: updated, ..
    } = blueice_ipc::read_server_message(&mut stream).unwrap()
    else {
        panic!("expected the prevented click to paint instead of navigating");
    };
    assert_ne!(
        std::fs::read(initial).unwrap(),
        std::fs::read(updated).unwrap(),
        "script mutation must change the published pixels",
    );
    blueice_ipc::write_client_message(&mut stream, &ClientMessage::GetDom).unwrap();
    let ServerMessage::Dom(dom) = blueice_ipc::read_server_message(&mut stream).unwrap() else {
        panic!("expected the same document after the click");
    };
    assert!(dom.contains("default prevented"), "{dom}");

    blueice_ipc::write_client_message(&mut stream, &ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    fixture.join().unwrap();
    shutdown_private_bluejs_host(&host_socket, &token);
    host.join().unwrap();
    let _ = std::fs::remove_file(host_socket);
}

#[test]
fn real_subprocess_executes_an_opted_in_inline_bluets_profile_and_reports_source_free_outcomes() {
    // This proves the process seam, rather than just the in-process runner:
    // parsed classic/module declarations travel through real HTTP navigation,
    // the core-owned profile executes them before the navigation reply, and
    // the frontend can observe only bounded outcome metadata.
    let socket_path = unique_socket_path("inline-bluets");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-bluets-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ib-gk");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>inline BlueTS process proof</main>",
            "<script type=\"application/x-blueice-typescript\">",
            "blueiceDocumentText();",
            "</script>",
            "<script type=\"application/x-blueice-typescript-module\">",
            "blueiceDocumentText();",
            "</script>",
            "<script type=\"application/x-blueice-typescript\">",
            "blueiceDocumentText(1);",
            "</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluets-profile",
            "core-script-document-text-v1",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(
        wait_for(&socket_path, Duration::from_secs(5)),
        "blueice-core never created its socket"
    );
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5))
        .expect("failed to connect to the real subprocess");
    blueice_ipc::client_handshake(&mut stream)
        .expect("the real subprocess must complete the protocol_version handshake");

    let url = format!("http://{addr}");
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate { url: url.clone() },
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { url }
    );
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { generation: 1, .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    let reports = match blueice_ipc::read_server_message(&mut stream).unwrap() {
        blueice_ipc::ServerMessage::BlueTsScriptReports(reports) => reports,
        other => panic!("expected BlueTsScriptReports, got {other:?}"),
    };
    assert_eq!(reports[0].source_position, None);
    assert_eq!(reports[1].source_position, None);
    let position = reports[2]
        .source_position
        .expect("a compiler rejection in the original inline source has a position");
    assert!(position.start < position.end);
    assert!(position.end as usize <= "blueiceDocumentText(1);".len());
    let mut without_positions = reports.clone();
    for report in &mut without_positions {
        report.source_position = None;
    }
    assert_eq!(
        without_positions,
        vec![
            blueice_ipc::BlueTsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueTsScriptKind::Classic,
                policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                source_position: None,
                outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueTsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 1,
                kind: blueice_ipc::BlueTsScriptKind::Module,
                policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                source_position: None,
                outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueTsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 2,
                kind: blueice_ipc::BlueTsScriptKind::Classic,
                policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                source_position: None,
                outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Rejected {
                    category: "BlueTS compilation rejected the page script".to_string(),
                },
            },
        ]
    );
    assert!(reports.iter().all(|report| match &report.outcome {
        blueice_ipc::BlueTsScriptExecutionOutcome::Executed => true,
        blueice_ipc::BlueTsScriptExecutionOutcome::Rejected { category } => {
            !category.contains("blueiceDocumentText(1)")
        }
    }));

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    let status = child
        .wait()
        .expect("failed to wait for blueice-core to exit");
    assert!(
        status.success(),
        "blueice-core must exit cleanly after Shutdown"
    );
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_executes_opted_in_standard_javascript_and_reports_source_free_outcomes() {
    // This is the Phase 13 page-host process proof: ordinary HTML scripts
    // travel through real HTTP navigation into the compiled core binary, share
    // its tab/document realm lifecycle, and expose only bounded outcomes.
    let socket_path = unique_socket_path("inline-bluejs");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-bluejs-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ij-gk");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>inline JavaScript process proof</main>",
            "<script>blueiceDocumentText(); blueiceDocumentOrigin();</script>",
            "<script type=\"module\">export const moduleAnswer = 43;</script>",
            "<script>const = malformed;</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluejs",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let url = format!("http://{addr}");
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate { url: url.clone() },
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { url }
    );
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { generation: 1, .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueJsScriptReports,
    )
    .unwrap();
    let reports = match blueice_ipc::read_server_message(&mut stream).unwrap() {
        blueice_ipc::ServerMessage::BlueJsScriptReports(reports) => reports,
        other => panic!("expected BlueJsScriptReports, got {other:?}"),
    };
    assert_eq!(
        reports,
        vec![
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 1,
                kind: blueice_ipc::BlueJsScriptKind::Module,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 2,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Rejected {
                    category: "JavaScript parsing rejected the page script".to_string(),
                },
            },
        ]
    );
    assert!(reports.iter().all(|report| match &report.outcome {
        blueice_ipc::BlueJsScriptExecutionOutcome::Executed => true,
        blueice_ipc::BlueJsScriptExecutionOutcome::Rejected { category } => {
            !category.contains("const = malformed")
        }
    }));

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_routes_an_explicit_page_lifecycle_to_the_private_bluejs_host() {
    // Exercise the production core binary on its explicit child-host route.
    // The server is the launcher's real child-host state machine; unlike the
    // regular in-process `--inline-bluejs` fixture, core reaches it only over
    // the capability-authenticated page-host protocol.
    let socket_path = unique_socket_path("oopj");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-out-of-process-bluejs-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("oopj-gk");
    let (host_socket, host_token, host) = spawn_private_bluejs_host("out-of-process-host");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>out-of-process JavaScript process proof</main>",
            "<script>globalThis.answer = 42;</script>",
            "<script type=\"module\">export const moduleAnswer = 43;</script>",
            "<script src=\"untrusted.js\"></script>",
            "<script type=\"application/x-blueice-typescript\">",
            "const broken: number = \"wrong\";",
            "</script>",
            "<script type=\"application/x-blueice-typescript\" src=\"https://private.test/secret.ts\"></script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--out-of-process-bluejs-socket",
            host_socket.to_str().unwrap(),
            "--out-of-process-bluejs-token",
            &host_token,
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let url = format!("http://{addr}");
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate { url: url.clone() },
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { url }
    );
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { generation: 1, .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueJsScriptReports,
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::BlueJsScriptReports(vec![
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 1,
                kind: blueice_ipc::BlueJsScriptKind::Module,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 2,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Rejected {
                    category: "external JavaScript declarations require an authorized loader"
                        .to_string(),
                },
            },
        ])
    );

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    let reply = blueice_ipc::read_server_message(&mut stream).unwrap();
    let blueice_ipc::ServerMessage::BlueTsScriptReports(reports) = reply else {
        panic!("expected public BlueTS reports: {reply:?}");
    };
    let [inline, external] = reports.as_slice() else {
        panic!("expected inline rejection and external denial: {reports:?}");
    };
    assert_eq!(inline.tab_id, 1);
    assert_eq!(inline.document_generation, 1);
    assert_eq!(inline.ordinal, 3);
    assert_eq!(inline.kind, blueice_ipc::BlueTsScriptKind::Classic);
    assert_eq!(
        inline.policy,
        blueice_ipc::BlueTsScriptRuntimePolicy::Checked
    );
    assert_eq!(
        inline.outcome,
        blueice_ipc::BlueTsScriptExecutionOutcome::Rejected {
            category: "BlueTS compilation rejected the page script".into(),
        }
    );
    let position = inline
        .source_position
        .expect("verified original inline range");
    assert!(position.start < position.end);
    assert!(position.end <= "const broken: number = \"wrong\";".len() as u32);
    assert_eq!(external.ordinal, 4);
    assert_eq!(external.source_position, None);
    assert_eq!(
        external.policy,
        blueice_ipc::BlueTsScriptRuntimePolicy::Checked
    );
    assert_eq!(
        external.outcome,
        blueice_ipc::BlueTsScriptExecutionOutcome::Rejected {
            category: "external BlueTS declarations require an authorized loader".into(),
        }
    );
    assert!(!format!("{reports:?}").contains("wrong"));
    assert!(!format!("{reports:?}").contains("private.test"));

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    shutdown_private_bluejs_host(&host_socket, &host_token);
    host.join().unwrap();
    let _ = std::fs::remove_file(&host_socket);
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_installs_the_fixed_core_http_profile_in_the_private_page_host() {
    // This covers the actual production ownership chain: a trusted startup
    // selector reaches core, core constructs its fixed manifest authorizer,
    // and only the resulting closed graph crosses the private page-host
    // protocol. The dynamically chosen loopback port is page data, not a
    // profile input: the compiled policy permits just its fixed path and
    // integrity at the live document's same canonical origin.
    const FIXTURE_PATH: &str = "/.blueice/core-page-http-fixture-v1.js";
    const FIXTURE_SOURCE: &str = "globalThis.corePageHttpFixture = 42;";
    let socket_path = unique_socket_path("ohp");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-oop-http-profile-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ohp-gk");
    let (host_socket, host_token, host) = spawn_private_bluejs_host("oop-http-profile");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requested_paths = Arc::new(Mutex::new(Vec::new()));
    let observed_paths = Arc::clone(&requested_paths);
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let bytes = stream.read(&mut request).unwrap();
            let path = std::str::from_utf8(&request[..bytes])
                .unwrap()
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap()
                .to_string();
            observed_paths.lock().unwrap().push(path.clone());
            let (content_type, body) = match path.as_str() {
                "/app/index.html" => (
                    "text/html",
                    concat!(
                        "<main>core HTTP profile</main>",
                        "<script src=\"/.blueice/core-page-http-fixture-v1.js\"></script>",
                        "<script>if (globalThis.corePageHttpFixture !== 42) throw new Error('fixture');</script>"
                    ),
                ),
                FIXTURE_PATH => ("application/javascript", FIXTURE_SOURCE),
                _ => ("text/plain", "missing fixture resource"),
            };
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .unwrap();
        }
    });

    let mut core = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--out-of-process-bluejs-socket",
            host_socket.to_str().unwrap(),
            "--out-of-process-bluejs-token",
            &host_token,
            "--out-of-process-bluejs-page-script-profile",
            "core-page-http-fixture-v1",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("must spawn core with the fixed HTTP page-script profile");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    let url = format!("http://{addr}/app/index.html");
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate { url: url.clone() },
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { url }
    );
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { generation: 1, .. }
    ));
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueJsScriptReports,
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::BlueJsScriptReports(vec![
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
            blueice_ipc::BlueJsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 1,
                kind: blueice_ipc::BlueJsScriptKind::Classic,
                outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
            },
        ])
    );
    assert_eq!(
        requested_paths.lock().unwrap().as_slice(),
        ["/app/index.html", FIXTURE_PATH]
    );

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(core.wait().unwrap().success());
    server.join().unwrap();
    shutdown_private_bluejs_host(&host_socket, &host_token);
    host.join().unwrap();
    let _ = std::fs::remove_file(&host_socket);
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_rebinds_inline_javascript_document_context_after_replacement() {
    // The current document origin is a copied, realm-local value. Exercise two
    // real navigations so a stale first-document callback would turn the second
    // document's explicit origin assertion into a source-free runtime failure.
    let socket_path = unique_socket_path("ij-repl");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-bluejs-replacement-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ijr-gk");

    let listener_one = TcpListener::bind("127.0.0.1:0").unwrap();
    let url_one = format!("http://{}", listener_one.local_addr().unwrap());
    let first_document_origin = url_one.clone();
    thread::spawn(move || {
        let (mut stream, _) = listener_one.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = format!(
            "<main>first JavaScript replacement document</main>\
             <script>if (blueiceDocumentOrigin() !== '{first_document_origin}') \
             {{ throw 'stale origin'; }}</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let listener_two = TcpListener::bind("127.0.0.1:0").unwrap();
    let url_two = format!("http://{}", listener_two.local_addr().unwrap());
    let second_document_origin = url_two.clone();
    thread::spawn(move || {
        let (mut stream, _) = listener_two.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = format!(
            "<main>second JavaScript replacement document</main>\
             <script>if (blueiceDocumentOrigin() !== '{second_document_origin}') \
             {{ throw 'stale origin'; }}</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluejs",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();

    for (expected_generation, url) in [(1, url_one), (2, url_two)] {
        blueice_ipc::write_client_message(
            &mut stream,
            &blueice_ipc::ClientMessage::Navigate { url },
        )
        .unwrap();
        assert!(matches!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::Navigated { .. }
        ));
        assert!(matches!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::FrameReady {
                generation,
                ..
            } if generation == expected_generation
        ));

        blueice_ipc::write_client_message(
            &mut stream,
            &blueice_ipc::ClientMessage::GetBlueJsScriptReports,
        )
        .unwrap();
        assert_eq!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::BlueJsScriptReports(vec![
                blueice_ipc::BlueJsScriptExecutionReport {
                    tab_id: 1,
                    document_generation: expected_generation,
                    ordinal: 0,
                    kind: blueice_ipc::BlueJsScriptKind::Classic,
                    outcome: blueice_ipc::BlueJsScriptExecutionOutcome::Executed,
                },
            ])
        );
    }

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_rejects_an_oversized_document_text_binding_before_inline_admission() {
    // The profile's document-text boundary has a core-selected 1 MiB contract
    // limit. Exercise it through real navigation and process IPC so the page
    // cannot turn a rejection into either source/diagnostic disclosure or a
    // partially admitted BlueJS program.
    const PRIVATE_BODY: &str = "PRIVATE_DOCUMENT_TOKEN_7c1a";
    const PRIVATE_SOURCE: &str = "PRIVATE_INLINE_SOURCE_TOKEN_8d2b";
    let socket_path = unique_socket_path("inline-contract");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-contract-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ic-gk");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let oversized_text = "x".repeat(1_048_577);
        let body = format!(
            "<main>{PRIVATE_BODY}{oversized_text}</main>\
             <script type=\"application/x-blueice-typescript\">\
             /* {PRIVATE_SOURCE} */ blueiceDocumentText();</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluets-profile",
            "core-script-document-text-v1",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();
    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate {
            url: format!("http://{addr}"),
        },
    )
    .unwrap();
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { .. }
    ));
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { generation: 1, .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    // Capture the actual public frame while the shared IPC reader handles its
    // normal timeout/partial-read semantics. The frame must not serialize any
    // page text or inline source, even when the decoded report is bounded.
    struct RecordingReader<'a> {
        stream: &'a mut UnixStream,
        bytes: Vec<u8>,
    }
    impl Read for RecordingReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let count = self.stream.read(buf)?;
            self.bytes.extend_from_slice(&buf[..count]);
            Ok(count)
        }
    }
    let mut recorded = RecordingReader {
        stream: &mut stream,
        bytes: Vec::new(),
    };
    let reports = match blueice_ipc::read_server_message(&mut recorded).unwrap() {
        blueice_ipc::ServerMessage::BlueTsScriptReports(reports) => reports,
        other => panic!("expected BlueTsScriptReports, got {other:?}"),
    };
    assert!(
        recorded.bytes.len() <= 512,
        "the public report frame is bounded"
    );
    let wire = std::str::from_utf8(&recorded.bytes[4..]).unwrap();
    assert!(!wire.contains(PRIVATE_BODY));
    assert!(!wire.contains(PRIVATE_SOURCE));
    assert!(!wire.contains(&"x".repeat(128)));
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].tab_id, 1);
    assert_eq!(reports[0].document_generation, 1);
    assert_eq!(reports[0].ordinal, 0);
    assert_eq!(reports[0].kind, blueice_ipc::BlueTsScriptKind::Classic);
    let blueice_ipc::BlueTsScriptExecutionOutcome::Rejected { category } = &reports[0].outcome
    else {
        panic!("the oversized document snapshot must reject before admission")
    };
    assert_eq!(category, "host binding contract rejected the page script");
    assert!(
        category.len() <= 64,
        "the real-page report must remain bounded"
    );
    assert!(!category.contains('x'));

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_keeps_opted_in_inline_bluets_reports_isolated_by_tab() {
    // The report query is an observation boundary, so prove it through the
    // compiled process rather than relying only on the executor's queue test:
    // two independently navigated tabs may execute, but draining one must not
    // disclose or discard the other tab's report.
    let socket_path = unique_socket_path("inline-bluets-tabs");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-bluets-tabs-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ibt-gk");

    let listener_one = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_one = listener_one.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener_one.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>first inline page</main>",
            "<script type=\"application/x-blueice-typescript\">",
            "blueiceDocumentText();",
            "</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });
    let listener_two = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_two = listener_two.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener_two.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>second inline page</main>",
            "<script type=\"application/x-blueice-typescript\">",
            "blueiceDocumentText();",
            "</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluets-profile",
            "core-script-document-text-v1",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::Navigate {
            url: format!("http://{addr_one}"),
        },
    )
    .unwrap();
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::Navigated { .. }
    ));
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::OpenTab {
            url: Some(format!("http://{addr_two}")),
        },
    )
    .unwrap();
    let tab_two = match blueice_ipc::read_server_message(&mut stream).unwrap() {
        blueice_ipc::ServerMessage::TabOpened { tab_id, .. } => tab_id,
        other => panic!("expected TabOpened, got {other:?}"),
    };
    assert_ne!(tab_two, 1, "the second page must own a distinct tab ID");
    assert!(matches!(
        blueice_ipc::read_server_message(&mut stream).unwrap(),
        blueice_ipc::ServerMessage::FrameReady { .. }
    ));

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    let (reply_tab, _, first_reports) =
        blueice_ipc::read_server_message_with_ids(&mut stream).unwrap();
    assert_eq!(reply_tab, Some(1));
    assert_eq!(
        first_reports,
        blueice_ipc::ServerMessage::BlueTsScriptReports(vec![
            blueice_ipc::BlueTsScriptExecutionReport {
                tab_id: 1,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueTsScriptKind::Classic,
                policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                source_position: None,
                outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Executed,
            },
        ])
    );

    blueice_ipc::write_client_message(
        &mut stream,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    assert_eq!(
        blueice_ipc::read_server_message_with_ids(&mut stream).unwrap(),
        (
            Some(1),
            None,
            blueice_ipc::ServerMessage::BlueTsScriptReports(Vec::new()),
        ),
        "draining tab one must neither replay its result nor drain tab two"
    );

    blueice_ipc::write_client_message_with_ids(
        &mut stream,
        Some(tab_two),
        None,
        &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
    )
    .unwrap();
    let (reply_tab, _, second_reports) =
        blueice_ipc::read_server_message_with_ids(&mut stream).unwrap();
    assert_eq!(reply_tab, Some(tab_two));
    assert_eq!(
        second_reports,
        blueice_ipc::ServerMessage::BlueTsScriptReports(vec![
            blueice_ipc::BlueTsScriptExecutionReport {
                tab_id: tab_two,
                document_generation: 1,
                ordinal: 0,
                kind: blueice_ipc::BlueTsScriptKind::Classic,
                policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                source_position: None,
                outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Executed,
            },
        ])
    );

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}

#[test]
fn real_subprocess_reexecutes_opted_in_inline_bluets_for_a_replacement_document() {
    // A replacement must receive a new page generation and a fresh execution
    // observation. Drive that lifecycle through the binary so it covers the
    // fetch, gatekeeper, session, realm-owner, and frontend IPC boundaries.
    // Keep the Unix-domain socket leaf short enough for macOS's
    // `sockaddr_un::sun_path` limit.
    let socket_path = unique_socket_path("ib-repl");
    let frame_dir = std::env::temp_dir().join(format!(
        "blueice-core-binary-test-inline-bluets-replacement-frames-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_dir_all(&frame_dir);
    let gatekeeper_path = clearing_gatekeeper("ibr-gk");

    let listener_one = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_one = listener_one.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener_one.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>first replacement document</main>",
            "<script type=\"application/x-blueice-typescript\">",
            "const text: string = blueiceDocumentText(); text;",
            "</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });
    let listener_two = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_two = listener_two.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener_two.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let body = concat!(
            "<main>second replacement document</main>",
            "<script type=\"application/x-blueice-typescript\">",
            "const text: string = blueiceDocumentText(); text;",
            "</script>"
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_blueice-core"))
        .args([
            "--socket",
            socket_path.to_str().unwrap(),
            "--frame-dir",
            frame_dir.to_str().unwrap(),
            "--gatekeeper-socket",
            gatekeeper_path.to_str().unwrap(),
            "--inline-bluets-profile",
            "core-script-document-text-v1",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn blueice-core");

    assert!(wait_for(&socket_path, Duration::from_secs(5)));
    let mut stream = connect_with_retry(&socket_path, Duration::from_secs(5)).unwrap();
    blueice_ipc::client_handshake(&mut stream).unwrap();

    for (expected_generation, address) in [(1, addr_one), (2, addr_two)] {
        blueice_ipc::write_client_message(
            &mut stream,
            &blueice_ipc::ClientMessage::Navigate {
                url: format!("http://{address}"),
            },
        )
        .unwrap();
        assert!(matches!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::Navigated { .. }
        ));
        assert!(matches!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::FrameReady {
                generation,
                ..
            } if generation == expected_generation
        ));

        blueice_ipc::write_client_message(
            &mut stream,
            &blueice_ipc::ClientMessage::GetBlueTsScriptReports,
        )
        .unwrap();
        assert_eq!(
            blueice_ipc::read_server_message(&mut stream).unwrap(),
            blueice_ipc::ServerMessage::BlueTsScriptReports(vec![
                blueice_ipc::BlueTsScriptExecutionReport {
                    tab_id: 1,
                    document_generation: expected_generation,
                    ordinal: 0,
                    kind: blueice_ipc::BlueTsScriptKind::Classic,
                    policy: blueice_ipc::BlueTsScriptRuntimePolicy::Checked,
                    source_position: None,
                    outcome: blueice_ipc::BlueTsScriptExecutionOutcome::Executed,
                },
            ])
        );
    }

    blueice_ipc::write_client_message(&mut stream, &blueice_ipc::ClientMessage::Shutdown).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!socket_path.exists());
    assert!(!frame_dir.exists());
}
