use crate::domain::models::Category;
use anyhow::{bail, Context, Result};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct TmdbSearchItem {
    pub id: u64,
    pub title_pt_br: String,
    pub title_original: String,
    pub year: String,
    pub category: Category,
}

#[derive(Debug, Clone)]
pub struct TmdbSeasonInfo {
    pub season_number: u32,
    pub year: String,
    pub episode_count: u32,
}

#[derive(Debug, Clone)]
pub struct PosterImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct TmdbDetails {
    pub id: u64,
    pub title_pt_br: String,
    pub title_original: String,
    pub year: String,
    pub category: Category,
    pub overview: String,
    pub genres: Vec<String>,
    pub vote_average: f32,
    pub runtime_label: String,
    pub poster: Option<PosterImage>,
    pub seasons: Vec<TmdbSeasonInfo>,
}

/// Dados extras (`append_to_response`) usados para achar um título em alfabeto latino.
#[derive(Deserialize, Default)]
struct TitleExtras {
    #[serde(default)]
    origin_country: Vec<String>,
    #[serde(default)]
    translations: TranslationsRaw,
    #[serde(default)]
    alternative_titles: AlternativeTitlesRaw,
}

#[derive(Deserialize, Default)]
struct TranslationsRaw {
    #[serde(default)]
    translations: Vec<TranslationRaw>,
}

#[derive(Deserialize)]
struct TranslationRaw {
    #[serde(default)]
    iso_639_1: String,
    #[serde(default)]
    iso_3166_1: String,
    #[serde(default)]
    data: TranslationDataRaw,
}

#[derive(Deserialize, Default)]
struct TranslationDataRaw {
    /// `title` em filmes, `name` em séries.
    #[serde(default, alias = "name")]
    title: Option<String>,
}

#[derive(Deserialize, Default)]
struct AlternativeTitlesRaw {
    /// `titles` em filmes, `results` em séries.
    #[serde(default, alias = "results")]
    titles: Vec<AlternativeTitleRaw>,
}

#[derive(Deserialize)]
struct AlternativeTitleRaw {
    #[serde(default)]
    iso_3166_1: String,
    #[serde(default)]
    title: String,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct GenreRaw {
    name: String,
}

#[derive(Deserialize)]
struct SearchMovieResp {
    results: Vec<MovieResult>,
}

#[derive(Deserialize)]
struct MovieResult {
    id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    original_title: String,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    overview: String,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    vote_average: f32,
    #[serde(default)]
    runtime: Option<u32>,
    #[serde(default)]
    genres: Vec<GenreRaw>,
    #[serde(flatten)]
    extras: TitleExtras,
}

#[derive(Deserialize)]
struct SearchTvResp {
    results: Vec<TvResult>,
}

#[derive(Deserialize)]
struct TvResult {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    original_name: String,
    #[serde(default)]
    first_air_date: Option<String>,
}

#[derive(Deserialize)]
struct TvDetailsResp {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    original_name: String,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    overview: String,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    vote_average: f32,
    #[serde(default)]
    number_of_seasons: u32,
    #[serde(default)]
    number_of_episodes: u32,
    #[serde(default)]
    genres: Vec<GenreRaw>,
    #[serde(default)]
    seasons: Vec<TvSeasonRaw>,
    #[serde(flatten)]
    extras: TitleExtras,
}

#[derive(Deserialize)]
struct TvSeasonRaw {
    season_number: u32,
    #[serde(default)]
    air_date: Option<String>,
    #[serde(default)]
    episode_count: u32,
}

pub struct TmdbClient {
    http: Client,
    api_key: String,
}

impl TmdbClient {
    pub fn new(api_key: &str) -> Result<Self> {
        let key = api_key.trim().to_string();
        if key.is_empty() {
            bail!("Chave da API do TMDB não configurada. Adicione nas Configurações.");
        }
        let http = Client::builder().build()?;
        Ok(Self { http, api_key: key })
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.api_key.len() > 40 || self.api_key.starts_with("eyJ") {
            req.bearer_auth(&self.api_key)
        } else {
            req.query(&[("api_key", self.api_key.as_str())])
        }
    }

    pub async fn search(&self, query: &str, category: Category) -> Result<Vec<TmdbSearchItem>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }

        if q.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(id) = q.parse::<u64>() {
                let details = self.get_details(id, category).await?;
                return Ok(vec![TmdbSearchItem {
                    id: details.id,
                    title_pt_br: details.title_pt_br,
                    title_original: details.title_original,
                    year: details.year,
                    category,
                }]);
            }
        }

        match category {
            Category::Movie => {
                let req = self
                    .http
                    .get("https://api.themoviedb.org/3/search/movie")
                    .query(&[("language", "pt-BR"), ("query", q)]);
                let resp = self
                    .apply_auth(req)
                    .send()
                    .await
                    .context("Erro ao consultar TMDB search/movie")?;
                if !resp.status().is_success() {
                    bail!("TMDB retornou HTTP {}", resp.status());
                }
                let data: SearchMovieResp = resp.json().await?;
                Ok(data
                    .results
                    .into_iter()
                    .take(15)
                    .map(|m| TmdbSearchItem {
                        id: m.id,
                        title_pt_br: m.title,
                        title_original: m.original_title,
                        year: extract_year(m.release_date.as_deref()),
                        category: Category::Movie,
                    })
                    .collect())
            }
            Category::Series => {
                let req = self
                    .http
                    .get("https://api.themoviedb.org/3/search/tv")
                    .query(&[("language", "pt-BR"), ("query", q)]);
                let resp = self
                    .apply_auth(req)
                    .send()
                    .await
                    .context("Erro ao consultar TMDB search/tv")?;
                if !resp.status().is_success() {
                    bail!("TMDB retornou HTTP {}", resp.status());
                }
                let data: SearchTvResp = resp.json().await?;
                Ok(data
                    .results
                    .into_iter()
                    .take(15)
                    .map(|t| TmdbSearchItem {
                        id: t.id,
                        title_pt_br: t.name,
                        title_original: t.original_name,
                        year: extract_year(t.first_air_date.as_deref()),
                        category: Category::Series,
                    })
                    .collect())
            }
        }
    }

    pub async fn get_details(&self, id: u64, category: Category) -> Result<TmdbDetails> {
        match category {
            Category::Movie => {
                let url = format!("https://api.themoviedb.org/3/movie/{id}");
                let req = self.http.get(url).query(&[
                    ("language", "pt-BR"),
                    ("append_to_response", "translations,alternative_titles"),
                ]);
                let resp = self.apply_auth(req).send().await?;
                if !resp.status().is_success() {
                    bail!("TMDB movie/{id} retornou HTTP {}", resp.status());
                }
                let m: MovieResult = resp.json().await?;
                let (title_pt_br, title_original) =
                    latinize_titles(m.title, m.original_title, &m.extras);
                let poster = match m.poster_path.as_deref() {
                    Some(p) if !p.is_empty() => self.fetch_poster(p).await.ok(),
                    _ => None,
                };
                let runtime_label = m
                    .runtime
                    .filter(|&r| r > 0)
                    .map(|r| format!("{}h {:02}min", r / 60, r % 60))
                    .unwrap_or_default();

                Ok(TmdbDetails {
                    id: m.id,
                    title_pt_br,
                    title_original,
                    year: extract_year(m.release_date.as_deref()),
                    category: Category::Movie,
                    overview: m.overview,
                    genres: m.genres.into_iter().map(|g| g.name).collect(),
                    vote_average: m.vote_average,
                    runtime_label,
                    poster,
                    seasons: Vec::new(),
                })
            }
            Category::Series => {
                let url = format!("https://api.themoviedb.org/3/tv/{id}");
                let req = self.http.get(url).query(&[
                    ("language", "pt-BR"),
                    ("append_to_response", "translations,alternative_titles"),
                ]);
                let resp = self.apply_auth(req).send().await?;
                if !resp.status().is_success() {
                    bail!("TMDB tv/{id} retornou HTTP {}", resp.status());
                }
                let t: TvDetailsResp = resp.json().await?;
                let (title_pt_br, title_original) =
                    latinize_titles(t.name, t.original_name, &t.extras);
                let poster = match t.poster_path.as_deref() {
                    Some(p) if !p.is_empty() => self.fetch_poster(p).await.ok(),
                    _ => None,
                };
                let runtime_label = format!(
                    "{} temporada(s) · {} episódio(s)",
                    t.number_of_seasons, t.number_of_episodes
                );
                let seasons = t
                    .seasons
                    .into_iter()
                    .map(|s| TmdbSeasonInfo {
                        season_number: s.season_number,
                        year: extract_year(s.air_date.as_deref()),
                        episode_count: s.episode_count,
                    })
                    .collect();

                Ok(TmdbDetails {
                    id: t.id,
                    title_pt_br,
                    title_original,
                    year: extract_year(t.first_air_date.as_deref()),
                    category: Category::Series,
                    overview: t.overview,
                    genres: t.genres.into_iter().map(|g| g.name).collect(),
                    vote_average: t.vote_average,
                    runtime_label,
                    poster,
                    seasons,
                })
            }
        }
    }

    async fn fetch_poster(&self, poster_path: &str) -> Result<PosterImage> {
        let url = format!("https://image.tmdb.org/t/p/w342{poster_path}");
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            bail!("Falha ao baixar pôster TMDB (HTTP {})", resp.status());
        }
        let bytes = resp.bytes().await?;
        let img = image::load_from_memory(&bytes)
            .context("Falha ao decodificar imagem do pôster TMDB")?
            .to_rgba8();
        let (w, h) = img.dimensions();
        Ok(PosterImage {
            width: w as usize,
            height: h as usize,
            rgba: img.into_raw(),
        })
    }
}

/// Indica se o título tem letras fora do alfabeto latino (kanji, kana, hangul, cirílico...).
fn has_non_latin_letters(title: &str) -> bool {
    title.chars().any(|c| {
        c.is_alphabetic()
            && c >= '\u{0370}'
            // Latim com diacríticos adicionais (ex: vietnamita) e símbolos como "Ⅱ" ou "™"
            && !('\u{1E00}'..='\u{1EFF}').contains(&c)
            && !('\u{2000}'..='\u{218F}').contains(&c)
    })
}

/// Melhor título em alfabeto latino: inglês primeiro (EUA de preferência), depois romaji/romanizado.
fn find_latin_title(extras: &TitleExtras) -> Option<String> {
    let usable = |title: &str| {
        let title = title.trim();
        (!title.is_empty() && !has_non_latin_letters(title)).then(|| title.to_string())
    };

    let english = |only_us: bool| {
        extras
            .translations
            .translations
            .iter()
            .filter(|t| t.iso_639_1 == "en" && (!only_us || t.iso_3166_1 == "US"))
            .find_map(|t| usable(t.data.title.as_deref()?))
    };
    let alternatives = &extras.alternative_titles.titles;
    let romanized = || {
        alternatives
            .iter()
            .filter(|t| {
                let kind = t.kind.as_deref().unwrap_or("").to_lowercase();
                ["romaji", "romanji", "romaniz", "romanis", "pinyin"]
                    .iter()
                    .any(|k| kind.contains(k))
            })
            .find_map(|t| usable(&t.title))
    };
    // Muitos romajis são cadastrados sem tipo, apenas com o país de origem da obra
    let from_origin_country = || {
        alternatives
            .iter()
            .filter(|t| extras.origin_country.contains(&t.iso_3166_1))
            .find_map(|t| usable(&t.title))
    };

    english(true)
        .or_else(|| english(false))
        .or_else(romanized)
        .or_else(from_origin_country)
}

/// Evita kanji e outras escritas não latinas em `(título PT-BR, título original)`.
/// Títulos já em alfabeto latino não são alterados.
fn latinize_titles(pt_br: String, original: String, extras: &TitleExtras) -> (String, String) {
    // Sem tradução PT-BR, o TMDB devolve o próprio título original no lugar dela
    let pt_non_latin = has_non_latin_letters(&pt_br);
    let original_non_latin = has_non_latin_letters(&original);
    if !pt_non_latin && !original_non_latin {
        return (pt_br, original);
    }

    match find_latin_title(extras) {
        Some(latin) => (
            if pt_non_latin { latin.clone() } else { pt_br },
            if original_non_latin { latin } else { original },
        ),
        // Sem alternativa latina: usa só o título PT-BR, se ele servir
        None if !pt_non_latin => (pt_br, String::new()),
        None => (pt_br, original),
    }
}

fn extract_year(date: Option<&str>) -> String {
    date.and_then(|d| d.get(0..4)).unwrap_or("").to_string()
}

/// Limpa nome de arquivo/pasta para sugerir um termo de busca no TMDB.
pub fn guess_search_query_from_name(raw_name: &str) -> String {
    static RE_CUT: OnceLock<Regex> = OnceLock::new();
    let re = RE_CUT.get_or_init(|| {
        Regex::new(r"(?i)\b(19\d{2}|20\d{2}|S\d{1,2}E\d{1,3}|S\d{1,2}|1080p|2160p|720p|480p|Blu-?Ray|WEB-?DL|WEBRip|REMUX|DVD|AC3|EAC3|DTS|TrueHD|x264|x265|H\.?264|H\.?265|HEVC)\b").unwrap()
    });
    let cleaned = raw_name.replace(['.', '_'], " ");
    let cut = if let Some(m) = re.find(&cleaned) {
        &cleaned[..m.start()]
    } else {
        &cleaned
    };
    cut.trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '(' || c == '[')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const KANJI: &str = "バイオハザード：ディジェネレーション";

    fn movie(translations: &str, alternatives: &str) -> (String, String) {
        let json = format!(
            r#"{{"id":1,"title":"Resident Evil: Degeneração","original_title":"{KANJI}",
                "origin_country":["JP"],
                "translations":{{"translations":[{translations}]}},
                "alternative_titles":{{"titles":[{alternatives}]}}}}"#
        );
        let m: MovieResult = serde_json::from_str(&json).unwrap();
        latinize_titles(m.title, m.original_title, &m.extras)
    }

    const ROMAJI: &str =
        r#"{"iso_3166_1":"JP","title":"Baiohazado: Dijenereshon","type":"Romaji"}"#;

    #[test]
    fn test_english_title_preferred_over_romaji() {
        let en = r#"{"iso_639_1":"en","iso_3166_1":"US","data":{"title":"Resident Evil: Degeneration"}}"#;
        let (pt, original) = movie(en, ROMAJI);
        assert_eq!(pt, "Resident Evil: Degeneração");
        assert_eq!(original, "Resident Evil: Degeneration");
    }

    #[test]
    fn test_romaji_used_without_english_title() {
        let empty_en = r#"{"iso_639_1":"en","iso_3166_1":"US","data":{"title":""}}"#;
        assert_eq!(movie(empty_en, ROMAJI).1, "Baiohazado: Dijenereshon");

        let untyped = r#"{"iso_3166_1":"FR","title":"Dégénération","type":""},
            {"iso_3166_1":"JP","title":"Baiohazado","type":""}"#;
        assert_eq!(movie("", untyped).1, "Baiohazado");
    }

    #[test]
    fn test_original_dropped_without_latin_title() {
        let (pt, original) = movie("", "");
        assert_eq!(pt, "Resident Evil: Degeneração");
        assert_eq!(original, "");
    }

    #[test]
    fn test_series_payload_and_missing_pt_br_title() {
        let t: TvDetailsResp = serde_json::from_str(
            r#"{"id":1,"name":"進撃の巨人","original_name":"進撃の巨人",
                "translations":{"translations":[
                    {"iso_639_1":"en","iso_3166_1":"US","data":{"name":"Attack on Titan"}}]},
                "alternative_titles":{"results":[
                    {"iso_3166_1":"JP","title":"Shingeki no Kyojin","type":"Romaji"}]}}"#,
        )
        .unwrap();
        let (pt, original) = latinize_titles(t.name, t.original_name, &t.extras);
        assert_eq!(pt, "Attack on Titan");
        assert_eq!(original, "Attack on Titan");
    }

    #[test]
    fn test_latin_titles_are_kept() {
        for title in [
            "Le Fabuleux Destin d'Amélie Poulain",
            "WALL·E",
            "Rocky Ⅱ",
            "Bố Già",
        ] {
            assert!(!has_non_latin_letters(title), "{title}");
        }
        for title in [KANJI, "기생충", "Сталкер"] {
            assert!(has_non_latin_letters(title), "{title}");
        }
    }
}
