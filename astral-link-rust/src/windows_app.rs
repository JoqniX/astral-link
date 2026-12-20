use crate::{detect::{Detector,unix_now},model::Config,rpc};
use std::{fs::{self,OpenOptions},io::Write,path::{Path,PathBuf},process::Command,sync::{Arc,Mutex},thread,time::{Duration,Instant}};
use tokio::sync::watch;
use tray_icon::{Icon,TrayIconBuilder,menu::{Menu,MenuEvent,MenuItem,PredefinedMenuItem}};
use windows_sys::Win32::{
    Foundation::{CloseHandle,GetLastError,ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{DispatchMessageW,MessageBoxW,PeekMessageW,TranslateMessage,MB_ICONERROR,MB_OK,MSG,PM_REMOVE},
};
const DEFAULT: &str = include_str!("../config.json");
fn wide(s:&str)->Vec<u16>{ s.encode_utf16().chain(Some(0)).collect() }
fn error(s:&str) {
    unsafe { MessageBoxW(std::ptr::null_mut(),wide(s).as_ptr(),wide("Astral Link").as_ptr(),MB_OK|MB_ICONERROR); }
}
fn log(dir:&Path,text:&str) {
    let path = dir.join("astral-link.log");
    if fs::metadata(&path).map(|m|m.len()>1024*1024).unwrap_or(false) {
        let _=fs::remove_file(dir.join("astral-link.previous.log"));
        let _=fs::rename(&path,dir.join("astral-link.previous.log"));
    }
    if let Ok(mut f)=OpenOptions::new().create(true).append(true).open(path) {
        let _=writeln!(f,"{} | {}",unix_now(),text);
    }
}
fn load(path:&Path)->Result<Config,String>{
    let raw=fs::read_to_string(path).map_err(|e|e.to_string())?;
    let cfg:Config=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e|e.to_string())?;
    cfg.validate()?;
    Ok(cfg)
}
fn open_file(path:&Path) { let _=Command::new("notepad.exe").arg(path).spawn(); }
fn restart_worker(id:&str, shared:Arc<Mutex<String>>) -> (watch::Sender<Option<serde_json::Value>>,thread::JoinHandle<()>) {
    let (tx,rx)=watch::channel(None);
    let id=id.to_string();
    let handle=thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt)=>rt.block_on(rpc::run(id,rx,shared)),
            Err(e)=>{ if let Ok(mut s)=shared.lock(){ *s=format!("RPC runtime error: {e}"); } }
        }
    });
    (tx,handle)
}
pub fn main(){
    // Session-local named mutex: one companion per signed-in Windows session.
    let name=wide("Local\\JoqniX.AstralLink");
    let mutex=unsafe{CreateMutexW(std::ptr::null(),0,name.as_ptr())};
    if mutex.is_null() { error("Cannot initialize Astral Link."); return; }
    if unsafe{GetLastError()}==ERROR_ALREADY_EXISTS { unsafe{CloseHandle(mutex)}; return; }
    if let Err(e)=run(){error(&e);}
    unsafe{CloseHandle(mutex)};
}
fn run()->Result<(),String>{
    let dir=PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA not set")?).join("AstralLink");
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let path=dir.join("config.json");
    if !path.exists(){fs::write(&path,DEFAULT).map_err(|e|e.to_string())?;}
    let mut cfg=load(&path).map_err(|e|format!("Invalid config.json: {e}\nEdit {}",path.display()))?;
    log(&dir,"Astral Link 0.2.0 started");
    let menu=Menu::new();
    let headline=MenuItem::new("Waiting for Artemis",false,None);
    let rpc_line=MenuItem::new("RPC idle",false,None);
    let pause=MenuItem::new("Pause automatic presence",true,None);
    let test=MenuItem::new("Test presence (manual)",true,None);
    let config=MenuItem::new("Edit configuration",true,None);
    let reload=MenuItem::new("Reload configuration",true,None);
    let logs=MenuItem::new("Open diagnostic log",true,None);
    let exit=MenuItem::new("Exit Astral Link",true,None);
    menu.append_items(&[&headline,&rpc_line,&PredefinedMenuItem::separator(),&pause,&test,&PredefinedMenuItem::separator(),&config,&reload,&logs,&PredefinedMenuItem::separator(),&exit]).map_err(|e|e.to_string())?;
    let img=image::load_from_memory(include_bytes!("../assets/astral_link.png")).map_err(|e|e.to_string())?.resize_exact(32,32,image::imageops::FilterType::Lanczos3).to_rgba8();
    let icon=Icon::from_rgba(img.into_raw(),32,32).map_err(|e|e.to_string())?;
    let tray=TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("JoqniX | Astral Link").with_icon(icon).build().map_err(|e|e.to_string())?;
    let shared=Arc::new(Mutex::new("RPC idle".to_string()));
    let (mut sender,mut worker)=restart_worker(&cfg.client_id,shared.clone());
    let mut detector=Detector::default();
    let mut paused=false;
    let mut test_since=None;
    let mut session=None;
    let mut detection="Waiting for Artemis".to_string();
    let mut previous=String::new();
    let mut rpc_previous=String::new();
    let mut last_scan:Option<Instant>=None;
    let mut quit=false;
    let mut last_label=String::new();
    while !quit {
        // Native Windows message loop on the same thread as the notification icon.
        unsafe{
            let mut msg:MSG=std::mem::zeroed();
            while PeekMessageW(&mut msg,std::ptr::null_mut(),0,0,PM_REMOVE)!=0{
                if msg.message==0x0012{quit=true;break;}
                TranslateMessage(&msg);DispatchMessageW(&msg);
            }
        }
        while let Ok(event)=MenuEvent::receiver().try_recv(){
            if event.id==*exit.id(){quit=true;}
            else if event.id==*pause.id(){
                paused=!paused;
                pause.set_text(if paused{"Resume automatic presence"}else{"Pause automatic presence"});
                test_since=None;
                test.set_text("Test presence (manual)");
            } else if event.id==*test.id(){
                test_since=if test_since.is_some(){None}else{Some(unix_now())};
                test.set_text(if test_since.is_some(){"Stop manual test"}else{"Test presence (manual)"});
            } else if event.id==*config.id(){open_file(&path);}
            else if event.id==*logs.id(){open_file(&dir.join("astral-link.log"));}
            else if event.id==*reload.id(){
                match load(&path){
                    Ok(next)=>{
                        if next.client_id!=cfg.client_id{
                            let _=sender.send(None);
                            drop(sender);
                            let _=worker.join();
                            (sender,worker)=restart_worker(&next.client_id,shared.clone());
                        }
                        cfg=next;
                        last_scan=None;
                        log(&dir,"Configuration reloaded");
                    }
                    Err(e)=>error(&format!("Configuration unchanged: {e}")),
                }
            }
        }
        if last_scan.map(|t|t.elapsed()>=Duration::from_secs(cfg.poll_seconds.clamp(1,30))).unwrap_or(true){
            (session,detection)=detector.scan(&cfg);
            last_scan=Some(Instant::now());
            if detection!=previous { log(&dir,&detection); previous=detection.clone(); }
        }
        let desired=if let Some(since)=test_since {
            Some(cfg.activity("125547773",since,true))
        } else if paused {None} else {session.as_ref().filter(|(id,_)|cfg.allowed(id)).map(|(id,since)|cfg.activity(id,*since,false))};
        sender.send_if_modified(|old|{if *old!=desired{*old=desired;true}else{false}});
        let rpc_status=shared.lock().map(|s|s.clone()).unwrap_or_default();
        if rpc_status!=rpc_previous{
            log(&dir,&rpc_status);
            rpc_line.set_text(&rpc_status);
            rpc_previous=rpc_status;
        }
        let label=if test_since.is_some(){"Manual test active"}else if paused{"Paused"}else{&detection};
        if label!=last_label {
            headline.set_text(label);
            let _=tray.set_tooltip(Some(format!("Astral Link | {}",label)));
            last_label=label.to_string();
        }
        thread::sleep(Duration::from_millis(200));
    }
    let _=sender.send(None);
    drop(sender);
    let _=worker.join();
    log(&dir,"Astral Link exited");
    Ok(())
}
