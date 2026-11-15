#[sqlx::test(migrations = "../../migrations")]
async fn direct_screen_open_and_reload_serve_app_without_masking_api_or_assets(pool: PgPool) {
    let mut app = app(pool);
    let web = app.config.storage.join("web-entry-fixture");
    std::fs::create_dir_all(web.join("assets")).unwrap();
    let index = b"<!doctype html><div id=\"root\">screen fixture</div>";
    std::fs::write(web.join("index.html"), index).unwrap();
    std::fs::write(web.join("assets/app.js"), b"/* asset fixture */").unwrap();
    Arc::make_mut(&mut app.config).web = web;
    let router = lkjmc_core::router(app);
    let screen = format!("/hosting/servers/{}/settings", Uuid::new_v4());
    // The same screen must work both on direct navigation and on reload.
    for path in ["/", screen.as_str(), screen.as_str(), "/future-client-screen", "/future-screen.v2"] {
        let response = router.clone().oneshot(HttpRequest::builder().uri(path)
            .header("accept", "text/html").header("cache-control", "no-cache")
            .body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(to_bytes(response.into_body(), 4096).await.unwrap().as_ref(), index);
    }
    let response = router.clone().oneshot(HttpRequest::builder().method("HEAD")
        .uri(&screen).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(to_bytes(response.into_body(), 4096).await.unwrap().is_empty());
    let response = router.clone().oneshot(HttpRequest::builder().uri("/assets/app.js")
        .body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(to_bytes(response.into_body(), 4096).await.unwrap().as_ref(), b"/* asset fixture */");
    let response = router.clone().oneshot(HttpRequest::builder().uri("/assets")
        .body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(response.headers()["location"], "/assets/");
    for (path, expected) in [
        ("/assets/missing.js", StatusCode::NOT_FOUND),
        ("/assets/", StatusCode::NOT_FOUND),
        ("/missing.css", StatusCode::NOT_FOUND),
        ("/missing.svg", StatusCode::NOT_FOUND),
        ("/api", StatusCode::NOT_FOUND),
        ("/api/", StatusCode::NOT_FOUND),
        ("/api/v1/unknown", StatusCode::NOT_FOUND),
        ("/internal", StatusCode::NOT_FOUND),
        ("/internal/", StatusCode::NOT_FOUND),
        ("/internal/v1/unknown", StatusCode::NOT_FOUND),
        ("/api/v1/me", StatusCode::UNAUTHORIZED),
        ("/api/v1/server-presets", StatusCode::UNAUTHORIZED),
        ("/api/v1/servers/00000000-0000-0000-0000-000000000001/settings", StatusCode::UNAUTHORIZED),
    ] {
        let response = router.clone().oneshot(HttpRequest::builder().uri(path)
            .header("accept", "text/html").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), expected, "{path}");
        assert_ne!(to_bytes(response.into_body(), 4096).await.unwrap().as_ref(), index, "{path}");
    }
}
