//! skills.sh 搜索与热门/趋势目录。

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::Deserialize;

use super::*;

const SKILLS_SH_BASE_URL: &str = "https://www.skills.sh";
const SKILLS_SH_POPULAR_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const SKILLS_SH_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Deserialize)]
struct SkillsShPageSkill {
    #[serde(default)]
    id: String,
    #[serde(rename = "skillId", default)]
    skill_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    installs: u64,
    #[serde(default)]
    source: String,
}

struct CachedPopular {
    fetched_at: Instant,
    skills: Vec<SkillsShDiscoverableSkill>,
}

static POPULAR_CACHE: OnceLock<Mutex<Option<CachedPopular>>> = OnceLock::new();

fn popular_cache() -> &'static Mutex<Option<CachedPopular>> {
    POPULAR_CACHE.get_or_init(|| Mutex::new(None))
}

impl SkillService {
    // ========== skills.sh 搜索 ==========

    /// 搜索 skills.sh 公共目录
    pub async fn search_skills_sh(
        query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<SkillsShSearchResult> {
        let client = crate::proxy::http_client::get();

        let url = url::Url::parse_with_params(
            "https://skills.sh/api/search",
            &[
                ("q", query),
                ("limit", &limit.to_string()),
                ("offset", &offset.to_string()),
            ],
        )?;

        let resp = client
            .get(url)
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json::<SkillsShApiResponse>()
            .await?;

        let skills = resp
            .skills
            .into_iter()
            .filter_map(|s| {
                Self::build_skills_sh_item(&s.id, &s.skill_id, &s.name, &s.source, s.installs)
            })
            .collect();

        Ok(SkillsShSearchResult {
            skills,
            total_count: resp.count,
            query: resp.query,
        })
    }

    // ========== skills.sh 热门/趋势目录 ==========

    /// 获取 skills.sh 热门与趋势技能列表（6 小时内存缓存；网络失败时降级内置热门快照）
    pub async fn get_popular_skills_sh(force_refresh: bool) -> SkillsShPopularResult {
        if !force_refresh {
            if let Ok(guard) = popular_cache().lock() {
                if let Some(cached) = guard.as_ref() {
                    if cached.fetched_at.elapsed() < SKILLS_SH_POPULAR_TTL {
                        return SkillsShPopularResult {
                            skills: cached.skills.clone(),
                            from_fallback: false,
                        };
                    }
                }
            }
        }

        match Self::fetch_popular_skills_sh().await {
            Ok(skills) if !skills.is_empty() => {
                if let Ok(mut guard) = popular_cache().lock() {
                    *guard = Some(CachedPopular {
                        fetched_at: Instant::now(),
                        skills: skills.clone(),
                    });
                }
                SkillsShPopularResult {
                    skills,
                    from_fallback: false,
                }
            }
            Ok(_) | Err(_) => {
                // 网络失败或页面结构变动：优先返回已有缓存，否则返回内置精选快照
                if let Ok(guard) = popular_cache().lock() {
                    if let Some(cached) = guard.as_ref() {
                        return SkillsShPopularResult {
                            skills: cached.skills.clone(),
                            from_fallback: true,
                        };
                    }
                }
                SkillsShPopularResult {
                    skills: Self::fallback_popular_skills(),
                    from_fallback: true,
                }
            }
        }
    }

    async fn fetch_popular_skills_sh() -> Result<Vec<SkillsShDiscoverableSkill>> {
        let (popular_res, trending_res) = tokio::join!(
            Self::fetch_skills_sh_page("/"),
            Self::fetch_skills_sh_page("/trending"),
        );

        let popular = popular_res?;
        let trending = trending_res.unwrap_or_default();
        Ok(Self::merge_popular_skills(popular, trending))
    }

    async fn fetch_skills_sh_page(path: &str) -> Result<Vec<SkillsShPageSkill>> {
        let client = crate::proxy::http_client::get();
        let url = format!("{}{}", SKILLS_SH_BASE_URL, path);
        let html = client
            .get(&url)
            .header("Accept", "text/html")
            .timeout(SKILLS_SH_TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;

        Self::parse_skills_sh_initial_skills(&html)
    }

    fn build_skills_sh_item(
        id: &str,
        skill_id: &str,
        name: &str,
        source: &str,
        installs: u64,
    ) -> Option<SkillsShDiscoverableSkill> {
        let parts: Vec<&str> = source.splitn(2, '/').collect();
        if parts.len() != 2 {
            return None;
        }
        let (owner, repo) = (parts[0].trim().to_string(), parts[1].trim().to_string());
        // 用与 download_repo 同一套坐标校验，而不是就地写启发式：下面这个
        // readme_url 最终交给 openExternal 打开，是和 build_skill_doc_url
        // 同一个 sink。原来的 `contains('.')` 既漏（`splitn(2, '/')` 允许
        // repo 里带 `/`，`owner/a/b` 能拼出三段路径），又误伤（GitHub 仓库
        // 名合法含点）。校验 owner 同时也保留了"过滤非 GitHub 来源"的效果
        // ——`skills.volces.com` 这类带点的 owner 本来就不是合法用户名。
        if Self::validate_repo_ref(&owner, &repo, "main").is_err() {
            return None;
        }
        let directory = skill_id.trim();
        if directory.is_empty() {
            return None;
        }
        let display_name = if name.trim().is_empty() {
            directory.to_string()
        } else {
            name.trim().to_string()
        };
        let key = if id.trim().is_empty() {
            format!("{}/{}/{}", owner, repo, directory)
        } else {
            id.trim().to_string()
        };
        Some(SkillsShDiscoverableSkill {
            key,
            name: display_name,
            directory: directory.to_string(),
            repo_owner: owner.clone(),
            repo_name: repo.clone(),
            repo_branch: "main".to_string(),
            installs,
            readme_url: Some(format!("https://github.com/{}/{}", owner, repo)),
        })
    }

    fn merge_popular_skills(
        popular: Vec<SkillsShPageSkill>,
        trending: Vec<SkillsShPageSkill>,
    ) -> Vec<SkillsShDiscoverableSkill> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        for entry in popular {
            let dedup = format!(
                "{}/{}",
                entry.source.to_ascii_lowercase(),
                entry.skill_id.to_ascii_lowercase()
            );
            if !seen.insert(dedup) {
                continue;
            }
            if let Some(item) = Self::build_skills_sh_item(
                &entry.id,
                &entry.skill_id,
                &entry.name,
                &entry.source,
                entry.installs,
            ) {
                out.push(item);
            }
        }

        for entry in trending {
            let dedup = format!(
                "{}/{}",
                entry.source.to_ascii_lowercase(),
                entry.skill_id.to_ascii_lowercase()
            );
            if !seen.insert(dedup) {
                continue;
            }
            // trending 页面数字为近期安装数而非累计总数，清零避免与累计安装数混淆
            if let Some(item) = Self::build_skills_sh_item(
                &entry.id,
                &entry.skill_id,
                &entry.name,
                &entry.source,
                0,
            ) {
                out.push(item);
            }
        }

        out
    }

    /// 从 skills.sh 页面 HTML 中提取内嵌的 `initialSkills` JSON 数组
    fn parse_skills_sh_initial_skills(html: &str) -> Result<Vec<SkillsShPageSkill>> {
        // 兼容 Next.js RSC 转义串 (`initialSkills\":`) 与普通 JSON (`initialSkills":`)
        let (slice, escaped) = if let Some(idx) = html.find(r#"initialSkills\":"#) {
            (&html[idx + r#"initialSkills\":"#.len()..], true)
        } else if let Some(idx) = html.find(r#"initialSkills":"#) {
            (&html[idx + r#"initialSkills":"#.len()..], false)
        } else {
            return Err(anyhow!("skills.sh page does not contain initialSkills"));
        };

        let raw_array = if escaped {
            let unescaped = slice
                .replace(r"\\", "\x00")
                .replace(r#"\""#, "\"")
                .replace('\x00', r"\");
            extract_json_array(&unescaped)
                .ok_or_else(|| anyhow!("Failed to locate initialSkills JSON array"))?
                .to_string()
        } else {
            extract_json_array(slice)
                .ok_or_else(|| anyhow!("Failed to locate initialSkills JSON array"))?
                .to_string()
        };

        let list: Vec<SkillsShPageSkill> = serde_json::from_str(&raw_array)?;
        Ok(list)
    }

    /// 内置精选热门 skills.sh 快照（仅在离线或源站不可达时兜底展示）
    fn fallback_popular_skills() -> Vec<SkillsShDiscoverableSkill> {
        const FALLBACK: &[(&str, &str, &str, u64)] = &[
            (
                "vercel-labs/skills",
                "find-skills",
                "find-skills",
                4_145_965,
            ),
            ("mattpocock/skills", "grill-me", "grill-me", 1_472_948),
            (
                "vercel-labs/agent-browser",
                "agent-browser",
                "agent-browser",
                1_325_947,
            ),
            (
                "mattpocock/skills",
                "improve-codebase-architecture",
                "improve-codebase-architecture",
                1_205_538,
            ),
            ("mattpocock/skills", "tdd", "tdd", 1_179_596),
            (
                "anthropics/skills",
                "frontend-design",
                "frontend-design",
                1_059_558,
            ),
            (
                "vercel-labs/agent-skills",
                "vercel-react-best-practices",
                "vercel-react-best-practices",
                859_064,
            ),
            (
                "vercel-labs/agent-skills",
                "web-design-guidelines",
                "web-design-guidelines",
                620_000,
            ),
            (
                "anthropics/skills",
                "skill-creator",
                "skill-creator",
                540_000,
            ),
            ("anthropics/skills", "mcp-builder", "mcp-builder", 420_000),
            ("anthropics/skills", "pdf", "pdf", 380_000),
            ("anthropics/skills", "docx", "docx", 340_000),
            ("anthropics/skills", "xlsx", "xlsx", 310_000),
            ("anthropics/skills", "pptx", "pptx", 295_000),
            (
                "obra/superpowers",
                "brainstorming",
                "brainstorming",
                480_000,
            ),
            (
                "obra/superpowers",
                "systematic-debugging",
                "systematic-debugging",
                410_000,
            ),
            (
                "obra/superpowers",
                "writing-plans",
                "writing-plans",
                390_000,
            ),
            (
                "obra/superpowers",
                "test-driven-development",
                "test-driven-development",
                360_000,
            ),
            (
                "supabase/agent-skills",
                "supabase-postgres-best-practices",
                "supabase-postgres-best-practices",
                270_000,
            ),
            ("cloudflare/skills", "cloudflare", "cloudflare", 220_000),
            (
                "nextlevelbuilder/ui-ux-pro-max-skill",
                "ui-ux-pro-max",
                "ui-ux-pro-max",
                310_000,
            ),
            (
                "coreyhaines31/marketingskills",
                "seo-audit",
                "seo-audit",
                180_000,
            ),
            (
                "expo/skills",
                "building-native-ui",
                "building-native-ui",
                160_000,
            ),
            (
                "better-auth/skills",
                "better-auth-best-practices",
                "better-auth-best-practices",
                145_000,
            ),
        ];

        FALLBACK
            .iter()
            .filter_map(|(source, skill_id, name, installs)| {
                Self::build_skills_sh_item("", skill_id, name, source, *installs)
            })
            .collect()
    }
}

/// 从以 `[` 开头的文本切片中提取完整的顶层 JSON 数组
fn extract_json_array(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    if !trimmed.starts_with('[') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escape = false;

    for (idx, ch) in trimmed.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&trimmed[..=idx]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_escaped_initial_skills_from_rsc_html() {
        let html = r#"<script>self.__next_f.push([1,"{\"initialSkills\":[{\"source\":\"vercel-labs/skills\",\"skillId\":\"find-skills\",\"name\":\"find-skills\",\"installs\":1000},{\"source\":\"bad.host/repo\",\"skillId\":\"ignored\",\"name\":\"ignored\",\"installs\":10}],\"other\":true}"])</script>"#;
        let parsed = SkillService::parse_skills_sh_initial_skills(html).unwrap();
        assert_eq!(parsed.len(), 2);
        let merged = SkillService::merge_popular_skills(parsed, vec![]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].repo_owner, "vercel-labs");
        assert_eq!(merged[0].repo_name, "skills");
        assert_eq!(merged[0].directory, "find-skills");
        assert_eq!(merged[0].installs, 1000);
    }

    #[test]
    fn merges_popular_and_trending_without_duplicates() {
        let popular = vec![SkillsShPageSkill {
            id: String::new(),
            skill_id: "find-skills".into(),
            name: "find-skills".into(),
            installs: 500,
            source: "vercel-labs/skills".into(),
        }];
        let trending = vec![
            SkillsShPageSkill {
                id: String::new(),
                skill_id: "find-skills".into(),
                name: "find-skills".into(),
                installs: 120,
                source: "vercel-labs/skills".into(),
            },
            SkillsShPageSkill {
                id: String::new(),
                skill_id: "frontend-design".into(),
                name: "frontend-design".into(),
                installs: 99,
                source: "anthropics/skills".into(),
            },
        ];

        let merged = SkillService::merge_popular_skills(popular, trending);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].installs, 500);
        assert_eq!(merged[1].directory, "frontend-design");
        assert_eq!(merged[1].installs, 0);
    }

    #[test]
    fn fallback_popular_skills_are_all_valid_coordinates() {
        let items = SkillService::fallback_popular_skills();
        assert!(items.len() >= 20);
        for item in items {
            assert!(SkillService::validate_repo_ref(
                &item.repo_owner,
                &item.repo_name,
                &item.repo_branch
            )
            .is_ok());
            assert!(!item.directory.is_empty());
        }
    }
}
