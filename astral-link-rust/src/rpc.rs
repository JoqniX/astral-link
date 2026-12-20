use serde_json::{json, Value};
use std::{io, sync::{Arc, Mutex}, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Frame = (u32, Vec<u8>);
const LIMIT: usize = 4 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(5);
async fn read_frame(r: &mut (impl AsyncRead + Unpin)) -> io::Result<Frame> {
    let mut h = [0u8;8];
    r.read_exact(&mut h).await?;
    let op = u32::from_le_bytes(h[..4].try_into().unwrap());
    let len = u32::from_le_bytes(h[4..].try_into().unwrap()) as usize;
    if len > LIMIT { return Err(io::Error::new(io::ErrorKind::InvalidData,"Oversized Discord packet")); }
    let mut body = vec![0;len];
    r.read_exact(&mut body).await?;
    Ok((op,body))
}
async fn write_frame(w: &mut (impl AsyncWrite + Unpin), op: u32, body: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(op.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body);
    w.write_all(&frame).await?;
    w.flush().await
}
async fn reader(mut read: ReadHalf<NamedPipeClient>, send: mpsc::Sender<io::Result<Frame>>) {
    loop {
        let frame = read_frame(&mut read).await;
        let end = frame.is_err();
        if send.send(frame).await.is_err() || end { break; }
    }
}
struct Connection {
    write: WriteHalf<NamedPipeClient>,
    frames: mpsc::Receiver<io::Result<Frame>>,
    task: JoinHandle<()>,
    count: u64,
}
impl Drop for Connection { fn drop(&mut self) { self.task.abort(); } }
impl Connection {
    async fn open(id: &str) -> Result<Self> {
        // Tokio uses asynchronous (overlapped) Windows named-pipe IO, matching the
        // native .NET prototype that worked. No Python, bot token or HTTP calls.
        for n in 0..10 {
            let name = format!(r"\\.\pipe\discord-ipc-{n}");
            let Ok(pipe) = ClientOptions::new().open(&name) else { continue };
            let (r,w) = tokio::io::split(pipe);
            let (tx,rx) = mpsc::channel(16);
            let mut c = Self { write:w, frames:rx, task:tokio::spawn(reader(r,tx)), count:0 };
            let hello = json!({"v":1,"client_id":id});
            let handshake = async {
                c.send(0,&hello).await?;
                c.wait_for("READY",true).await
            };
            if matches!(timeout(DEADLINE,handshake).await, Ok(Ok(()))) { return Ok(c); }
        }
        Err("Discord unavailable or handshake rejected".into())
    }
    async fn send(&mut self, op:u32, value:&Value) -> Result<()> {
        timeout(DEADLINE,write_frame(&mut self.write,op,&serde_json::to_vec(value)?)).await??;
        Ok(())
    }
    async fn frame(&mut self, frame: Option<io::Result<Frame>>) -> Result<Option<Value>> {
        let (op,body) = frame.ok_or("Discord pipe closed")??;
        match op {
            3 => { timeout(DEADLINE,write_frame(&mut self.write,4,&body)).await??; Ok(None) },
            2 => Err("Discord closed IPC".into()),
            1 => {
                let v: Value = serde_json::from_slice(&body)?;
                if v["evt"] == "ERROR" { return Err(format!("Discord rejected activity: {}",v["data"]["message"]).into()); }
                Ok(Some(v))
            },
            _ => Ok(None)
        }
    }
    async fn wait_for(&mut self, expected:&str, ready:bool) -> Result<()> {
        loop {
            let frame = self.frames.recv().await;
            if let Some(v) = self.frame(frame).await? {
                if (ready && v["evt"] == expected) || (!ready && v["nonce"] == expected) { return Ok(()); }
            }
        }
    }
    async fn set_activity(&mut self, activity: Option<Value>) -> Result<()> {
        self.count += 1;
        let nonce = format!("astral-{}-{}",std::process::id(),self.count);
        let payload = json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":activity},"nonce":nonce});
        self.send(1,&payload).await?;
        timeout(DEADLINE,self.wait_for(&nonce,false)).await??;
        Ok(())
    }
}
fn status(shared:&Arc<Mutex<String>>, text: impl Into<String>) {
    if let Ok(mut s) = shared.lock() { *s = text.into(); }
}
pub async fn run(id:String, mut desired:watch::Receiver<Option<Value>>, shared:Arc<Mutex<String>>) {
    loop {
        let next = desired.borrow_and_update().clone();
        if next.is_none() {
            status(&shared,"RPC idle");
            if desired.changed().await.is_err() { return; }
            continue;
        }
        status(&shared,"Connecting to Discord");
        let Ok(mut connection) = Connection::open(&id).await else {
            status(&shared,"Waiting for Discord IPC");
            tokio::select! {
                _ = sleep(Duration::from_secs(3)) => {},
                result = desired.changed() => { if result.is_err() { return; } }
            }
            continue;
        };
        let mut last: Option<Value> = None;
        loop {
            let current = desired.borrow_and_update().clone();
            if current != last {
                if let Err(e) = connection.set_activity(current.clone()).await {
                    status(&shared,format!("Discord RPC error: {e}"));
                    break;
                }
                last = current.clone();
            }
            if current.is_none() { status(&shared,"RPC cleared"); break; }
            status(&shared,"RPC published");
            tokio::select! {
                change = desired.changed() => {
                    if change.is_err() {
                        let _ = connection.set_activity(None).await;
                        return;
                    }
                }
                frame = connection.frames.recv() => {
                    if let Err(e) = connection.frame(frame).await {
                        status(&shared,format!("Discord RPC error: {e}"));
                        break;
                    }
                }
            }
        }
        // Give Discord a moment after errors; a disconnect immediately clears
        // the desired state and won't be re-published on retry.
        if desired.borrow().is_some() { sleep(Duration::from_secs(3)).await; }
    }
}
