//! 登录门禁与错误可解释性。
//! 旧版遇到「新上架 / 发现好书」等需要番茄账号的内容时，只返回空数组或吞掉错误，
//! 用户完全不知道为什么点不开。这里把服务端各种「未登录 / 无权限」信号统一翻译成
//! 可被界面直接展示的结构化提示。

use serde_json::{json, Value};

use crate::account;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    Ok,
    LoginRequired { feature: String, reason: String },
}

const LOGIN_KEYWORDS: &[&str] = &[
    "login", "未登录", "请登录", "请先登录", "登录番茄", "扫码登录", "登录后", "需要登录", "登录态", "授权", "expired", "token", "401", "403", "unauthorized",
    "not_login", "need_login", "user not found", "鉴权", "权限",
];

pub fn logged_in() -> bool {
    !account::get_cookie_header().is_empty()
}

/// 从接口的错误文案里判断是不是需要登录
pub fn classify_error(feature: &str, err: &str) -> Gate {
    let low = err.to_lowercase();
    if LOGIN_KEYWORDS.iter().any(|k| low.contains(&k.to_lowercase())) {
        Gate::LoginRequired {
            feature: feature.to_string(),
            reason: err.to_string(),
        }
    } else {
        Gate::Ok
    }
}

/// 判断响应体是否携带登录/权限错误码
pub fn classify_payload(feature: &str, payload: &Value) -> Gate {
    let code = crate::util::str_of(&payload["code"]);
    let msg = format!("{} {}", code, crate::util::str_of(&payload["message"]));
    classify_error(feature, &msg)
}

/// 内容为空且没有登录态时，明确告诉用户「需要登录才能看」而不是空白页面
pub fn empty_or_login(feature: &str, empty: bool, payload: Option<&Value>) -> Gate {
    if let Some(p) = payload {
        let gate = classify_payload(feature, p);
        if gate != Gate::Ok {
            return gate;
        }
    }
    if empty && !logged_in() {
        return Gate::LoginRequired {
            feature: feature.to_string(),
            reason: format!("「{feature}」需要登录番茄账号后才能查看，扫码登录即可解锁"),
        };
    }
    Gate::Ok
}

/// 统一包装成前端可直接渲染的 JSON：requiresLogin / message / feature
pub fn gate_json(gate: &Gate) -> Value {
    match gate {
        Gate::Ok => json!({ "requiresLogin": false }),
        Gate::LoginRequired { feature, reason } => json!({
            "requiresLogin": true,
            "feature": feature,
            "reason": reason,
            "message": format!("「{feature}」需要登录番茄账号才能查看"),
        }),
    }
}

pub fn login_banner(feature: &str) -> Value {
    json!({
        "requiresLogin": true,
        "feature": feature,
        "message": format!("「{feature}」需要登录番茄账号才能查看"),
        "reason": "部分榜单、新书与推荐内容由番茄服务端按账号下发，未登录时接口返回空列表。",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 识别登录错误() {
        assert!(matches!(classify_error("新上架", "code 401 need login"), Gate::LoginRequired { .. }));
        assert!(matches!(classify_error("新上架", "请先登录番茄账号"), Gate::LoginRequired { .. }));
        assert_eq!(classify_error("新上架", "网络超时"), Gate::Ok);
    }

    #[test]
    fn 门禁提示包含功能名() {
        let g = Gate::LoginRequired { feature: "发现好书".into(), reason: "need login".into() };
        assert_eq!(gate_json(&g)["requiresLogin"], true);
        assert_eq!(gate_json(&g)["feature"], "发现好书");
    }
}
