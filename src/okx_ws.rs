use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

use crate::{config::StreamConfig, error::AppError};

pub type OkxWsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, Clone, Serialize)]
pub struct SubscribeRequest {
    pub op: &'static str,
    pub args: Vec<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OkxWsMessage {
    pub event: Option<String>,
    pub arg: Option<Value>,
    pub data: Option<Vec<Value>>,
    pub code: Option<String>,
    pub msg: Option<String>,
}

pub struct OkxWsClient {
    pub ws_url: String,
    pub reconnect_backoff_secs: u64,
    pub reconnect_backoff_max_secs: u64,
}

impl OkxWsClient {
    pub fn new(ws_url: String, stream: StreamConfig) -> Self {
        Self {
            ws_url,
            reconnect_backoff_secs: stream.reconnect_backoff_secs,
            reconnect_backoff_max_secs: stream.reconnect_backoff_max_secs,
        }
    }

    pub async fn connect(&self) -> Result<OkxWsStream, AppError> {
        let (ws, _response) = connect_async(&self.ws_url).await?;
        Ok(ws)
    }

    pub async fn subscribe(&self, ws: &mut OkxWsStream, args: Vec<Value>) -> Result<(), AppError> {
        let payload = serde_json::to_string(&SubscribeRequest {
            op: "subscribe",
            args,
        })?;
        ws.send(Message::Text(payload)).await?;
        Ok(())
    }

    pub async fn next_text(&self, ws: &mut OkxWsStream) -> Result<Option<String>, AppError> {
        while let Some(item) = ws.next().await {
            let msg = item?;
            match msg {
                Message::Text(t) => return Ok(Some(t)),
                Message::Binary(bin) => return Ok(Some(String::from_utf8_lossy(&bin).to_string())),
                Message::Ping(payload) => {
                    ws.send(Message::Pong(payload)).await?;
                }
                Message::Pong(_) => continue,
                Message::Close(_) => return Ok(None),
                Message::Frame(_) => continue,
            }
        }
        Ok(None)
    }
}

pub fn parse_ws_text(text: &str) -> Result<OkxWsMessage, AppError> {
    Ok(serde_json::from_str::<OkxWsMessage>(text)?)
}

pub fn is_subscribed_ack(msg: &OkxWsMessage) -> bool {
    matches!(msg.event.as_deref(), Some("subscribe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_subscribe_ack() {
        let raw = r#"{"event":"subscribe","arg":{"channel":"tickers","instId":"BTC-USDT-SWAP"}}"#;
        let msg = parse_ws_text(raw).expect("parse ws msg");
        assert!(is_subscribed_ack(&msg));
    }

    #[test]
    fn parse_data_message() {
        let raw = r#"{"arg":{"channel":"tickers"},"data":[{"last":"1"}]}"#;
        let msg = parse_ws_text(raw).expect("parse ws data");
        assert!(msg.data.is_some());
    }

    #[test]
    fn reject_bad_json() {
        let err = parse_ws_text("not-json").expect_err("must fail");
        match err {
            AppError::Json(_) => {}
            _ => panic!("unexpected error variant"),
        }
    }
}
