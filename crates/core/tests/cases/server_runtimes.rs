async fn runtime_owner(app: &App) -> Actor {
    let owner=account(app,"Runtime owner",false).await;
    sqlx::query("INSERT INTO trust_ranks(id,name,server_count,concurrent_servers,memory_mib,cpu_millis,storage_mib) VALUES(99,'Runtime test',20,8,131072,48000,1048576)").execute(&app.db).await.unwrap();
    sqlx::query("UPDATE accounts SET trust_rank=99 WHERE id=$1").bind(owner.id).execute(&app.db).await.unwrap();
    owner
}
fn runtime_catalog() -> Vec<lkjmc_core::server_runtime::Runtime> {
    serde_json::from_str(include_str!("../../../../ops/server-runtimes.lock.json")).unwrap()
}
#[sqlx::test(migrations = "../../migrations")]
async fn runtime_creation_freezes_exact_build_and_rejects_ambiguous_or_small_packs(pool: PgPool) {
    let mut app=app(pool);app.presets=Arc::new(runtime_catalog());
    let owner=runtime_owner(&app).await;
    let request=|kind:&str,version:&str,loader:Option<&str>,memory:i32| serde_json::from_value::<Command>(json!({"type":"server_create","name":"Runtime world","software":kind,"version":version,"loader_version":loader,"memory_mib":memory,"cpu_millis":6000,"storage_mib":16384,"visibility":"public","community":null})).unwrap();
    for command in [request("paper","1.21.11",None,4096),request("forge","1.20.1",Some("47.4.10"),4096)] {
        assert!(commands::execute(&app,&owner,Request{request_id:Uuid::new_v4(),command}).await.is_err());
    }
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM servers").fetch_one(&app.db).await.unwrap(),0);
    let made=run(&app,&owner,request("paper","1.21.11",Some("116"),4096)).await;
    let server=id(&made,"server_id");
    let descriptor:Value=sqlx::query_scalar("SELECT runtime FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(descriptor["loader_version"],"116");
    assert_eq!(descriptor["java"],21);
    let (_,view)=http(&app,&owner,"GET","/api/v1/play",json!({}),false).await;
    assert!(!view.to_string().contains("fill-data.papermc.io"));
    let forge=run(&app,&owner,request("forge","1.20.1",Some("47.4.10"),12288)).await;
    let idle:i32=sqlx::query_scalar("SELECT idle_seconds FROM servers WHERE id=$1").bind(id(&forge,"server_id")).fetch_one(&app.db).await.unwrap();
    assert_eq!(idle,1800);
    let (_,catalog)=http(&app,&owner,"GET","/api/v1/server-presets",json!({}),false).await;
    assert!(!catalog.to_string().contains("installer.jar"));
}

#[sqlx::test(migrations = "../../migrations")]
async fn direct_ingress_scopes_credentials_deduplicates_wakes_and_reports_startup_failure(pool: PgPool) {
    let app=app(pool);let owner=runtime_owner(&app).await;
    let server=custom_server(&app,owner.id).await;
    let runtime=runtime_catalog().into_iter().find(|r|r.software=="forge").unwrap();
    sqlx::query("UPDATE servers SET software='forge',version='1.20.1',runtime=$2,capabilities=$3,desired='stopped',observed='stopped',memory_mib=12288,cpu_millis=6000 WHERE id=$1")
        .bind(server).bind(serde_json::to_value(&runtime).unwrap()).bind(runtime.capabilities()).execute(&app.db).await.unwrap();
    let token=auth::random_token();
    sqlx::query("INSERT INTO service_credentials(id,name,token_hash,role,server_id) VALUES($1,'direct-test',$2,'direct',$3)").bind(Uuid::new_v4()).bind(auth::hash(&token)).bind(server).execute(&app.db).await.unwrap();
    let path=format!("/internal/v1/direct/{server}");
    let status=json!({"public_address":"pack.example:25593","wake":false});
    let login=json!({"public_address":"pack.example:25593","wake":true});
    let (code,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(code,StatusCode::OK,"{view}");assert_eq!(view["state"],"sleeping");
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(),0);
    let (a,b)=tokio::join!(host_http(&app,&token,&path,login.clone()),host_http(&app,&token,&path,login.clone()));
    assert_eq!(a.0,StatusCode::OK,"{}",a.1);assert_eq!(b.0,StatusCode::OK,"{}",b.1);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs WHERE kind='server.start'").fetch_one(&app.db).await.unwrap(),1);
    sqlx::query("UPDATE jobs SET state='leased',lease_until=now()+interval '90 seconds',created_at=now()-interval '5 minutes' WHERE server_id=$1").bind(server).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET maintenance=true,observed='starting' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(view["state"],"starting");assert_eq!(view["ready"],false);assert_eq!(view["startup_timeout_seconds"],600);
    sqlx::query("UPDATE jobs SET state='succeeded' WHERE server_id=$1").bind(server).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE servers SET maintenance=false,observed='running',address='10.203.62.100:25565',last_observed_at=now() WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,status.clone()).await;
    assert_eq!(view["ready"],true);assert_eq!(view["backend"],"10.203.62.100:25565");
    sqlx::query("UPDATE servers SET observed='stopped',desired='stopped',error='{}' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,login.clone()).await;
    assert_eq!(view["state"],"error");assert!(view["backend"].is_null());
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM jobs").fetch_one(&app.db).await.unwrap(),1);
    sqlx::query("UPDATE servers SET visibility='private',error=NULL WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let (_,view)=host_http(&app,&token,&path,login).await;assert_eq!(view["state"],"unavailable");
    assert_eq!(host_http(&app,&token,&format!("/internal/v1/direct/{}",Uuid::new_v4()),status).await.0,StatusCode::FORBIDDEN);
    assert_eq!(host_http(&app,&token,"/internal/v1/observations",json!({"server_id":server,"observed":"running"})).await.0,StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
async fn runtime_start_rollback_is_terminal_and_clears_capacity_reservation(pool: PgPool) {
    let app=app(pool);let owner=runtime_owner(&app).await;
    let server=custom_server(&app,owner.id).await;
    sqlx::query("UPDATE servers SET desired='stopped',observed='stopped' WHERE id=$1").bind(server).execute(&app.db).await.unwrap();
    let submitted=run(&app,&owner,Command::ServerStart{id:server}).await;
    let token=host_token(&app).await;
    let (_,polled)=host_http(&app,&token,"/internal/v1/poll",json!({})).await;
    let job=&polled["job"];assert_eq!(job["id"],submitted["job_id"]);
    let (code,_)=host_http(&app,&token,&format!("/internal/v1/jobs/{}/context",id(job,"id")),json!({"lease_token":job["lease_token"]})).await;
    assert_eq!(code,StatusCode::OK);
    let (code,result)=host_http(&app,&token,&format!("/internal/v1/jobs/{}/ack",id(job,"id")),json!({"lease_token":job["lease_token"],"state":"failed","result":{"effect":"rolled_back","observed":"stopped"}})).await;
    assert_eq!(code,StatusCode::OK,"{result}");
    let state:Value=sqlx::query_scalar("SELECT jsonb_build_object('desired',desired,'observed',observed,'maintenance',maintenance,'error',error) FROM servers WHERE id=$1").bind(server).fetch_one(&app.db).await.unwrap();
    assert_eq!(state["desired"],"stopped");assert_eq!(state["observed"],"stopped");assert_eq!(state["maintenance"],false);assert!(state["error"].is_string());
    run(&app,&owner,Command::ServerStart{id:server}).await;
}
