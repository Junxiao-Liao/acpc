use serde_json::{Value, json};

pub enum RpcMessage {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    Response {
        id: Value,
        outcome: Result<Value, RpcError>,
    },
}

#[derive(Debug, serde::Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

pub fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

pub fn notification(method: &str, params: &Value) -> Value {
    json!({"jsonrpc":"2.0","method":method,"params":params})
}

pub fn result(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

pub fn parse(value: &Value) -> Result<RpcMessage, &'static str> {
    let object = value.as_object().ok_or("message must be an object")?;
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("jsonrpc must be 2.0");
    }

    let has_method = object.contains_key("method");
    let has_result = object.contains_key("result");
    let has_error = object.contains_key("error");
    if has_method && (has_result || has_error) {
        return Err("method cannot be mixed with result or error");
    }

    if has_method {
        let method = object
            .get("method")
            .and_then(Value::as_str)
            .ok_or("method must be a string")?
            .to_owned();
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        if let Some(id) = object.get("id") {
            if !valid_id(id, false) {
                return Err("request id must be a string or integer");
            }
            return Ok(RpcMessage::Request {
                id: id.clone(),
                method,
                params,
            });
        }
        return Ok(RpcMessage::Notification { method, params });
    }

    if has_result == has_error {
        return Err("response must contain exactly one of result or error");
    }
    let id = object.get("id").ok_or("response id is required")?;
    if !valid_id(id, true) {
        return Err("response id must be a string, integer, or null");
    }
    let outcome = if has_result {
        Ok(object.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let error = object.get("error").cloned().unwrap_or(Value::Null);
        Err(serde_json::from_value::<RpcError>(error).map_err(|_| "malformed error object")?)
    };
    Ok(RpcMessage::Response {
        id: id.clone(),
        outcome,
    })
}

fn valid_id(value: &Value, response: bool) -> bool {
    match value {
        Value::String(_) => true,
        Value::Number(number) => number.as_i64().is_some() || number.as_u64().is_some(),
        Value::Null => response,
        _ => false,
    }
}
