//! 本地轻量意图识别器：纯 Rust 实现的字符 n-gram 向量相似度 + 关键词槽位抽取。
//!
//! 不联网、不加载大模型，毫秒级判断用户意图并抓取关键词，交给 Agent 自动执行工具、
//! 生成结构化结果卡片。只做「分类 + 抽槽」，不做文本生成。

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Intent {
    SearchBooks,
    SearchDramas,
    DownloadBook,
    OfflineDownload,
    Shelf,
    BookDetail,
    ReadBook,
    BookSearch,
    Login,
    Settings,
    DataDir,
    Help,
}

#[derive(Clone, Debug)]
pub struct ParsedIntent {
    pub intent: Intent,
    pub confidence: f32,
    /// 抽取出的书名 / 作者 / 搜索词
    pub query: String,
    /// txt / md / epub
    pub format: String,
    /// 供卡片展示的关键词
    pub keywords: Vec<String>,
}

/// 每个意图的例句原型；用字符 2-gram + 3-gram 向量做余弦相似度
const PROTOTYPES: &[(Intent, &[&str])] = &[
    (Intent::SearchBooks, &[
        "搜索三体", "搜一下诡秘之主", "找一本历史小说", "有没有好看的玄幻小说",
        "帮我查一下这本书", "三体", "推荐小说", "搜书名", "找作者", "这本书是谁写的",
    ]),
    (Intent::SearchDramas, &[
        "搜短剧闪婚", "找一部重生短剧", "有什么短剧", "播放短剧", "看短剧",
        "短剧推荐", "找短剧", "短剧排行榜",
    ]),
    (Intent::DownloadBook, &[
        "下载三体为 epub", "把这本书导出成 txt", "导出小说到本地", "下载整本",
        "保存成 md", "下载《诡秘之主》", "导出书籍",
    ]),
    (Intent::OfflineDownload, &[
        "离线下载三体", "缓存这本书离线看", "下载离线包", "离线阅读",
        "断网能看吗", "加到离线书架", "离线模式",
    ]),
    (Intent::Shelf, &[
        "查看书架", "我的书架有哪些书", "书架", "我收藏的书", "看书架",
    ]),
    (Intent::BookDetail, &[
        "查看三体的详情", "这本书简介", "书籍信息", "目录", "有多少章",
        "看一下这本书", "打开详情",
    ]),
    (Intent::ReadBook, &[
        "打开三体阅读", "继续读", "读这本书", "开始阅读", "阅读第一章",
        "打开书", "看书",
    ]),
    (Intent::BookSearch, &[
        "在书里搜索关键词", "书内搜索", "全书搜索", "查找章节里的内容",
        "这本书里有没有提到", "搜正文", "全文检索",
    ]),
    (Intent::Login, &[
        "登录番茄账号", "扫码登录", "我登录了吗", "登录状态", "退出登录",
        "需要登录吗", "解锁账号",
    ]),
    (Intent::Settings, &[
        "打开设置", "字号调大", "换主题", "修改下载目录", "设置 Agent",
        "配置 MCP", "偏好设置", "设置",
    ]),
    (Intent::DataDir, &[
        "数据存在哪里", "应用数据目录", "书存在哪个文件夹", "本地文件路径",
        "离线书目录", "日志在哪", "数据目录",
    ]),
    (Intent::Help, &[
        "你能做什么", "帮助", "怎么用", "使用说明", "介绍一下功能",
    ]),
];

/// 强触发词：出现即大幅加权，保证「下载」「离线」「短剧」等不会误判
const STRONG: &[(Intent, &[&str])] = &[
    (Intent::OfflineDownload, &["离线", "断网", "缓存", "offline"]),
    (Intent::DownloadBook, &["下载", "导出", "保存成", "保存到本地", "epub", "txt", "markdown"]),
    (Intent::SearchDramas, &["短剧", "红果", "剧集", "分集"]),
    (Intent::BookSearch, &["书内搜索", "全书搜索", "全文检索", "搜正文", "书里搜"]),
    (Intent::Shelf, &["书架", "收藏的书"]),
    (Intent::Login, &["登录", "扫码", "账号"]),
    (Intent::DataDir, &["数据目录", "存在哪", "哪个文件夹", "日志在哪", "存储路径"]),
    (Intent::Settings, &["设置", "配置", "字号", "主题", "mcp"]),
    (Intent::Help, &["帮助", "能做什么", "怎么用"]),
    (Intent::ReadBook, &["阅读", "读一下", "继续读", "打开书"]),
    (Intent::BookDetail, &["简介", "详情", "目录", "多少章"]),
];

fn ngrams(s: &str) -> HashMap<String, f32> {
    let chars: Vec<char> = s.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let mut v = HashMap::new();
    for n in 2..=3 {
        if chars.len() < n { continue; }
        for i in 0..=chars.len() - n {
            let key: String = chars[i..i + n].iter().collect();
            *v.entry(key).or_insert(0.0) += 1.0;
        }
    }
    // 单字兜底，短词也能有相似度
    if chars.len() < 2 {
        for c in chars {
            *v.entry(c.to_string()).or_insert(0.0) += 1.0;
        }
    }
    let norm = v.values().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.values_mut() { *x /= norm; }
    }
    v
}

fn cosine(a: &HashMap<String, f32>, b: &HashMap<String, f32>) -> f32 {
    a.iter().map(|(k, v)| b.get(k).map(|w| v * w).unwrap_or(0.0)).sum()
}

/// 识别意图 + 抽取关键词
pub fn classify(message: &str) -> ParsedIntent {
    let lower = message.to_lowercase();
    let vec_in = ngrams(&lower);
    let mut scores: HashMap<Intent, f32> = HashMap::new();
    for (intent, samples) in PROTOTYPES {
        let mut best = 0.0f32;
        for s in *samples {
            best = best.max(cosine(&vec_in, &ngrams(s)));
        }
        *scores.entry(*intent).or_insert(0.0) += best * 2.0;
    }
    for (intent, words) in STRONG {
        for w in *words {
            if lower.contains(w) {
                *scores.entry(*intent).or_insert(0.0) += 1.2;
            }
        }
    }
    // 复合触发词优先级更高，避免「离线下载」被判成普通导出
    for phrase in ["离线下载", "下载离线包", "离线阅读", "离线包"] {
        if lower.contains(phrase) {
            *scores.entry(Intent::OfflineDownload).or_insert(0.0) += 3.0;
        }
    }
    for phrase in ["书内搜索", "全文检索", "搜正文"] {
        if lower.contains(phrase) {
            *scores.entry(Intent::BookSearch).or_insert(0.0) += 3.0;
        }
    }
    let (intent, score) = scores.iter().max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .map(|(k, v)| (*k, *v)).unwrap_or((Intent::Help, 0.0));

    let format = if lower.contains("epub") { "epub" }
        else if lower.contains("md") || lower.contains("markdown") { "md" }
        else if lower.contains("txt") { "txt" }
        else { "txt" }.to_string();

    let query = extract_query(message, intent);
    let keywords: Vec<String> = if query.is_empty() { vec![] } else { vec![query.clone()] };
    ParsedIntent {
        intent,
        confidence: (score / 4.0).clamp(0.0, 1.0),
        query,
        format,
        keywords,
    }
}

/// 优先取书名号内容；否则剥离触发词、停用词与标点，留下书名/作者/关键词
fn extract_query(msg: &str, intent: Intent) -> String {
    if let Some(a) = msg.find('《') {
        let start = a + '《'.len_utf8();
        if let Some(b) = msg[start..].find('》') {
            let t = msg[start..start + b].trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    let mut s = msg.to_string();
    let strip: &[&str] = match intent {
        Intent::SearchDramas => &["搜一下", "搜索", "搜", "找一部", "找", "播放", "看", "短剧", "红果", "剧集", "推荐", "有没有", "什么"],
        Intent::DownloadBook | Intent::OfflineDownload => &[
            "离线下载", "下载离线包", "下载", "导出", "保存到本地", "保存成", "缓存", "整本", "离线", "离线阅读", "离线看",
            "把", "到", "为", "成", "格式", " txt", " md", " epub", "小说", "书", "这本", "帮我", "一下", "吧",
        ],
        Intent::BookSearch => &["在书里搜索", "书内搜索", "全书搜索", "全文检索", "搜正文", "搜一下", "搜索", "查找", "这本书里", "里面", "有没有", "提到", "关键词", "的"],
        Intent::Shelf | Intent::Login | Intent::Settings | Intent::DataDir | Intent::Help => &[],
        _ => &[
            "搜一下", "搜索", "找一本", "找", "有没有", "关于", "小说", "帮我", "推荐", "查一下",
            "查看", "打开", "阅读", "继续读", "读一下", "看", "这本书", "详情", "简介", "目录", "一下", "吧", "的",
        ],
    };
    for p in strip {
        s = s.replace(p, " ");
    }
    for c in ['《', '》', '“', '”', '"', '\'', '，', '。', '、', '？', '!', '！', '：', ':', '；', ';'] {
        s = s.replace(c, " ");
    }
    s.split_whitespace()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 意图分类与关键词抽取() {
        let a = classify("三体");
        assert_eq!(a.intent, Intent::SearchBooks);
        assert_eq!(a.query, "三体");

        let b = classify("离线下载《诡秘之主》");
        assert_eq!(b.intent, Intent::OfflineDownload);
        assert_eq!(b.query, "诡秘之主");

        let c = classify("把三体导出成 epub");
        assert_eq!(c.intent, Intent::DownloadBook);
        assert_eq!(c.format, "epub");
        assert_eq!(c.query, "三体");

        let d = classify("搜短剧闪婚");
        assert_eq!(d.intent, Intent::SearchDramas);
        assert_eq!(d.query, "闪婚");

        let e = classify("数据存在哪里");
        assert_eq!(e.intent, Intent::DataDir);
    }
}
