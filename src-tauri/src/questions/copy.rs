//! A copy of a page for the person: one HTML file that any browser opens and
//! prints, with the questions, the pictures and the answers in it. It is a file to
//! read and to give away, so it says nothing of the chat, the environment or the
//! folder it is from, and nothing reads it back.
//!
//! Every text in it is the agent's or the person's and goes in escaped, whatever
//! it has in it. The file has no script, and says so itself (`POLICY`): it loads
//! nothing, and its pictures are in it.

use super::page::{Item, Page};
use super::pages::shown;
use super::store::Answer;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::fmt::Write;

/// What of a page goes into its copy.
#[derive(Debug)]
pub(crate) struct Copied {
    /// None where it does not read: what the answers are to is then known by
    /// their ids alone.
    pub page: Option<Page>,
    /// In the order of `Page::pictures`; None for one that does not read.
    pub pictures: Vec<Option<Vec<u8>>>,
    pub answers: Vec<Answer>,
    /// These are older answers, as the newest do not read.
    pub recovered: bool,
    pub sent: Sent,
}

/// What the chat has of a page's answers, as far as is known.
#[derive(Debug, PartialEq)]
pub(crate) enum Sent {
    Never,
    These,
    /// Older ones.
    Others,
    /// Some are on their way, or nobody can tell whether they arrived.
    Untold,
}

/// Nothing but what is in the file.
const POLICY: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

const STYLE: &str = "\
:root{color-scheme:light dark;--ink:light-dark(#1d2021,#fbf1c7);--muted:light-dark(#493e32,#d5c4a1);--ground:light-dark(#fffdf3,#1d2021);\
--card:light-dark(#fbf1c7,#32302f);--line:light-dark(#d5c4a1,#504945);--good:light-dark(#426131,#b5d68e);--warn:light-dark(#72510b,#f4c767)}\
*{box-sizing:border-box}body{margin:0;background:var(--ground);color:var(--ink);font:16px/1.5 'Segoe UI',system-ui,sans-serif;\
overflow-wrap:anywhere}main{max-width:820px;margin:0 auto;padding:32px 20px 64px}h1,h2,h3,p,ul,figure{margin:0}h1{font-size:28px;line-height:1.25}\
h2{font-size:20px;margin:36px 0 12px}h3{font-size:16px;white-space:pre-wrap}.state{color:var(--muted);margin-top:8px}\
article{background:var(--card);border:1px solid var(--line);border-radius:8px;padding:16px 18px;margin-top:12px}ul{list-style:none;padding:0;\
margin-top:10px}li{padding:2px 0 2px 26px;position:relative}li::before{content:'\\25CB';position:absolute;left:4px;color:var(--muted)}\
li.chosen{font-weight:600}li.chosen::before{content:'\\25CF';color:var(--good)}.why,.answer,.open{margin-top:10px;white-space:pre-wrap}\
.why{color:var(--muted)}.open{color:var(--warn);font-weight:600}figure{margin-top:12px}img{max-width:100%;height:auto;border:1px solid var(--line)}\
figcaption{color:var(--muted);font-size:14px}@media print{article{break-inside:avoid}}";

/// A text as it stands on a page, with nothing in it that HTML would read.
fn text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in shown(text).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

impl Copied {
    /// What the file is to be called, before what Windows takes in a name
    /// (`Downloads::look`).
    pub fn name(&self) -> String {
        let title = self.page.as_ref().map_or_else(|| "Question page".into(), |page| shown(&page.title));
        // A slash would begin a name of its own there.
        let title: String = title.replace(['/', '\\'], "-").chars().take(100).collect();
        format!("{}.html", title.trim())
    }

    pub fn html(&self) -> String {
        let (title, language) = match &self.page {
            Some(page) => (text(&page.title), text(&page.language)),
            None => ("Answers to a question page".into(), "en".into()),
        };
        let mut out = format!(
            "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" \
             content=\"{POLICY}\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n\
             <style>{STYLE}</style>\n</head>\n<body>\n<main>\n<h1 lang=\"{language}\" dir=\"auto\">{title}</h1>\n<p class=\"state\">{}</p>\n",
            self.state()
        );
        match &self.page {
            Some(page) => self.sections(&mut out, page, &language),
            None => {
                for answer in &self.answers {
                    let option = answer.option.as_ref().map(|option| format!("<p class=\"answer\">Option: {}</p>\n", text(option)));
                    let _ = write!(
                        out,
                        "<article>\n<h3>{}</h3>\n{}{}</article>\n",
                        text(&answer.item),
                        option.unwrap_or_default(),
                        words(answer)
                    );
                }
            }
        }
        out.push_str("</main>\n</body>\n</html>\n");
        out
    }

    fn state(&self) -> String {
        let count = self.answers.len();
        let mut said = match &self.page {
            Some(page) => format!("{count} of {} answered.", page.items().count()),
            None => "The questions could not be read: these are the answers, by the ids of their items.".into(),
        };
        if self.recovered {
            said.push_str(" The newest answers could not be read: these are the ones saved before them.");
        }
        said.push_str(match self.sent {
            Sent::These => " These answers were sent to the chat.",
            Sent::Others => " The answers were changed after they were sent to the chat.",
            Sent::Untold => " The answers were being sent to the chat, and it is not known yet whether they arrived.",
            Sent::Never if count > 0 => " These answers were not sent to the chat.",
            Sent::Never => "",
        });
        said
    }

    fn sections(&self, out: &mut String, page: &Page, language: &str) {
        let mut pictures = self.pictures.iter();
        for section in &page.sections {
            let _ = write!(out, "<section>\n<h2 lang=\"{language}\" dir=\"auto\">{}</h2>\n", text(&section.title));
            for item in &section.items {
                self.item(out, item, language, &mut pictures);
            }
            out.push_str("</section>\n");
        }
    }

    fn item<'a>(&self, out: &mut String, item: &Item, language: &str, pictures: &mut impl Iterator<Item = &'a Option<Vec<u8>>>) {
        let answer = self.answers.iter().find(|answer| answer.item == item.id);
        let _ = write!(out, "<article>\n<h3 lang=\"{language}\" dir=\"auto\">{}</h3>\n", text(&item.question));
        for picture in &item.pictures {
            let caption = text(&picture.caption);
            let image = match pictures.next().and_then(Option::as_ref) {
                Some(png) => format!("<img alt=\"{caption}\" src=\"data:image/png;base64,{}\">", STANDARD.encode(png)),
                None => "<p>This picture could not be read.</p>".into(),
            };
            let _ = writeln!(out, "<figure lang=\"{language}\">{image}<figcaption dir=\"auto\">{caption}</figcaption></figure>");
        }
        let chosen = answer.and_then(|answer| answer.option.as_deref());
        if !item.options.is_empty() {
            let _ = writeln!(out, "<ul lang=\"{language}\">");
            for option in &item.options {
                // Not by its look alone.
                let (class, mark) =
                    if chosen == Some(&option.id) { (" class=\"chosen\"", " <b lang=\"en\">(chosen)</b>") } else { ("", "") };
                let _ = writeln!(out, "<li{class}><span dir=\"auto\">{}</span>{mark}</li>", text(&option.label));
            }
            out.push_str("</ul>\n");
        }
        if let Some(advice) = &item.recommendation {
            let option = advice.option.as_ref().and_then(|id| item.options.iter().find(|option| option.id == *id));
            let option = option.map(|option| format!("<bdi lang=\"{language}\">{}</bdi>. ", text(&option.label))).unwrap_or_default();
            let _ = writeln!(out, "<p class=\"why\"><b>Recommended:</b> {option}<bdi lang=\"{language}\">{}</bdi></p>", text(&advice.why));
        }
        match answer {
            Some(answer) => out.push_str(&words(answer)),
            None => out.push_str("<p class=\"open\">Not answered</p>\n"),
        }
        out.push_str("</article>\n");
    }
}

/// What the person wrote, beside an option or without one.
fn words(answer: &Answer) -> String {
    if answer.words.trim().is_empty() {
        return String::new();
    }
    let label = if answer.option.is_some() { "Comment" } else { "Answer" };
    format!("<p class=\"answer\"><b>{label}:</b> <bdi>{}</bdi></p>\n", text(&answer.words))
}
