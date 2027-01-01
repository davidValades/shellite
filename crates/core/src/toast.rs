//! What a notification says and shows, taken from its original text (XML).

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..rest.find('>')?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

/// Where a click on it leads, if that is an address anybody can open. Everything else in `launch` is
/// for the program that sent it.
pub fn link(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    if !tag.starts_with(char::is_whitespace) || !attr(tag, "activationType")?.eq_ignore_ascii_case("protocol") {
        return None;
    }
    attr(tag, "launch").filter(|l| is_link(l))
}
/// `ms-settings:…` or `https://…`, but no file and nothing that starts a program by its path.
fn is_link(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !["file", "shell"].iter().any(|n| scheme.eq_ignore_ascii_case(n))
}

/// What a notification offers besides reading it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    /// The class of the program that takes answers, once it is known.
    pub activator: u128,
    /// What it wants to hear when the notification itself is clicked.
    pub launch: Option<String>,
    pub buttons: Vec<Button>,
    pub reply: Option<Reply>,
    /// Every field for text, by name, with what is in it from the start. They go along with each answer.
    pub inputs: Vec<(String, String)>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub to: Press,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// An address anybody can open.
    Link(String),
    /// Words only the program understands.
    Program(String),
}
/// A field to write an answer in.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// Its name in `inputs`.
    pub field: String,
    pub hint: String,
    /// The button that sends it. The label may be empty.
    pub label: String,
    pub arguments: String,
}
impl Answer {
    /// Whether anything here is of use only with the program that sent it.
    pub fn needs_program(&self) -> bool {
        self.launch.is_some() || self.reply.is_some() || self.buttons.iter().any(|b| matches!(b.to, Press::Program(_)))
    }
    /// What is left when that program cannot be reached.
    pub fn without_program(mut self) -> Answer {
        self.buttons.retain(|b| matches!(b.to, Press::Link(_)));
        Answer { buttons: self.buttons, ..Answer::default() }
    }
    /// The fields as they are sent, with this written in the one for a reply.
    pub fn filled(&self, text: Option<&str>) -> Vec<(String, String)> {
        let field = self.reply.as_ref().map(|r| r.field.as_str());
        self.inputs.iter().map(|(k, v)| (k.clone(), text.filter(|_| field == Some(k)).unwrap_or(v).to_string())).collect()
    }
}

/// The buttons and the field of a notification. Putting it off and choosing from a list are left out: nothing is
/// decided for somebody who cannot see the choice.
pub fn answer(xml: &str) -> Answer {
    let mut out = Answer::default();
    let Some((_, root, rest)) = tags(xml).find(|t| t.0 == "toast") else { return out };
    if !attr(root, "activationType").is_some_and(|t| t.eq_ignore_ascii_case("protocol")) {
        out.launch = Some(attr(root, "launch").unwrap_or_default());
    }
    let (mut choice, mut hints, mut actions) = (false, vec![], vec![]);
    // The words may hold anything, so what looks like a button there is none.
    for (name, tag, _) in tags(rest).skip_while(|t| t.0 != "actions").take_while(|t| t.0 != "/actions") {
        let get = |n| attr(tag, n).unwrap_or_default();
        match name {
            "input" if get("type").eq_ignore_ascii_case("text") => {
                out.inputs.push((get("id"), get("defaultInput")));
                hints.push(get("placeHolderContent"));
            }
            "input" => choice = true,
            "action" if !get("placement").eq_ignore_ascii_case("contextMenu") => actions.push(tag),
            _ => {}
        }
    }
    let field = out.inputs.first().map(|i| i.0.clone());
    let to = |tag: &str| {
        let arguments = attr(tag, "arguments").unwrap_or_default();
        match attr(tag, "activationType").unwrap_or_default().to_ascii_lowercase().as_str() {
            "protocol" => is_link(&arguments).then_some(Press::Link(arguments)),
            "" | "foreground" | "background" if !choice => Some(Press::Program(arguments)),
            _ => None,
        }
    };
    // The one that belongs to the field, or else the first one the program gets.
    let ours = |tag: &&str| matches!(to(tag), Some(Press::Program(_)));
    let sends = field.as_ref().and_then(|f| {
        let named = actions.iter().position(|t| ours(t) && attr(t, "hint-inputId").as_ref() == Some(f));
        named.or_else(|| actions.iter().position(|t| ours(t) && attr(t, "hint-inputId").is_none()))
    });
    for (i, tag) in actions.into_iter().enumerate() {
        let label = attr(tag, "content").unwrap_or_default().trim().to_string();
        match (to(tag), &field) {
            (Some(Press::Program(arguments)), Some(field)) if sends == Some(i) => {
                out.reply = Some(Reply { field: field.clone(), hint: std::mem::take(&mut hints[0]), label, arguments });
            }
            // Some have only a picture.
            (Some(to), _) if !label.is_empty() && out.buttons.len() < 5 => out.buttons.push(Button { label, to }),
            _ => {}
        }
    }
    out
}

/// The class that takes answers for an app of a package, from the description of the package.
pub fn activator<'a>(manifest: &'a str, app: &str) -> Option<&'a str> {
    let mut inside = false;
    for (name, tag, _) in tags(manifest) {
        match name {
            "Application" => inside = attr(tag, "Id").as_deref() == Some(app),
            "/Application" => inside = false,
            // The part before the colon can be anything.
            _ if inside && name.ends_with(":ToastNotificationActivation") => {
                let at = tag.find("ToastActivatorCLSID")?;
                return tag[at..].split(['"', '\'']).nth(1);
            }
            _ => {}
        }
    }
    None
}

/// The name, the attributes and what follows, for each tag that is not in a comment or in quoted text.
fn tags(xml: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        rest = &rest[rest.find('<')? + 1..];
        if let Some((_, end)) = [("!--", "-->"), ("![CDATA[", "]]>")].into_iter().find(|(start, _)| rest.starts_with(start)) {
            rest = &rest[rest.find(end)? + end.len()..];
            continue;
        }
        let end = end_of_tag(rest)?;
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let n = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
        return Some((tag[..n].trim_end_matches('/'), &tag[n..], rest));
    })
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a notification is done with after an answer, and with it the text in its field. `written`: what was sent, if it was
/// a text. `draft`: what is in the field now. Nothing that somebody wrote goes before a program has taken it.
pub fn over(taken: bool, written: Option<&str>, draft: &str) -> bool {
    let (sent, draft) = (written.unwrap_or_default().trim(), draft.trim());
    if taken {
        written.is_none() || draft.is_empty() || draft == sent
    } else {
        written.is_none() && draft.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_text_stays_until_it_is_taken() {
        // Taken, also by a program that took its time while the same text was still there.
        assert!(over(true, Some("yes"), "yes ") && over(true, Some("yes"), "") && over(true, None, ""));
        // By then it says something else.
        assert!(!over(true, Some("yes"), "yes, at ten"));
        // Nobody took it, or not in time.
        assert!(!over(false, Some("yes"), "yes") && !over(false, Some("yes"), ""));
        assert!(over(false, None, "") && !over(false, None, "begun"));
    }

    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let to = |l: &str| Some(l.to_string());
        assert_eq!(link(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(link("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            // Only the program itself knows what this means.
            r#"<toast launch="ms-settings:printers"/>"#,
            r#"<toast activationType="foreground" launch="ms-settings:printers"/>"#,
            r#"<toast activationType="protocol"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(link(x), None, "{x}");
        }
    }
    #[test]
    fn finds_what_can_be_answered() {
        let program = |label: &str, args: &str| Button { label: label.into(), to: Press::Program(args.into()) };
        let a = answer(
            r#"<toast launch="chat=1&amp;b"><visual><binding><text><![CDATA[<actions><action content="no" arguments="x"/>]]></text></binding></visual><!-- <actions> -->
            <actions><input id="t" type="text" placeHolderContent="Write &gt;" defaultInput="Hi"/>
            <action content="Like" arguments="like" activationType="background"/>
            <action content="Send" arguments="send=1" hint-inputId="t" activationType='background'/>
            <action content="Web" arguments="https://example.com" activationType="protocol"/>
            <action content="Run" arguments="C:\a.exe" activationType="protocol"/>
            <action content="Later" arguments="snooze" activationType="system"/>
            <action content="Mute" arguments="mute" placement="contextMenu"/>
            <action content="" imageUri="a.png" arguments="picture"/></actions></toast>"#,
        );
        assert_eq!(a.launch.as_deref(), Some("chat=1&b"));
        assert_eq!(a.buttons, [program("Like", "like"), Button { label: "Web".into(), to: Press::Link("https://example.com".into()) }]);
        assert_eq!(a.reply, Some(Reply { field: "t".into(), hint: "Write >".into(), label: "Send".into(), arguments: "send=1".into() }));
        assert_eq!((a.filled(Some("ok")), a.filled(None)), (vec![("t".into(), "ok".into())], vec![("t".into(), "Hi".into())]));
        assert!(a.needs_program());
        let left = a.without_program();
        assert_eq!((left.buttons.len(), left.needs_program()), (1, false));
        // Without a name for its button, the first one sends the text.
        let a = answer(r#"<toast><actions><input id="t" type="text"/><action content="A" arguments="a"/><action content="B" arguments="b"/></actions></toast>"#);
        assert_eq!((a.reply.unwrap().arguments, a.buttons), ("a".into(), vec![program("B", "b")]));
    }
    #[test]
    fn decides_nothing_that_is_not_shown() {
        let a = answer(
            r#"<toast activationType="protocol" launch="https://example.com"><actions><input id="when" type="selection" defaultInput="5"><selection id="5" content="5 min"/></input><action content="Move" arguments="move"/></actions></toast>"#,
        );
        assert_eq!(a, Answer::default());
        // Text with nothing to send it.
        assert_eq!(answer(r#"<toast><actions><input id="t" type="text"/></actions></toast>"#).reply, None);
        for x in ["", "<", "<toast", "<!--", "<![CDATA[", "<toast><actions><action content='", "<toast><actions><action content='ą'", "<toasts/>"] {
            assert!(answer(x).buttons.is_empty(), "{x}");
        }
    }
    #[test]
    fn finds_the_class_of_an_app() {
        let m = r#"<Package><!-- <Application Id="App"> --><Applications><Application Id="Other"><desktop:ToastNotificationActivation ToastActivatorCLSID="1"/></Application>
            <Application Id="App" Executable="a.exe"><Extensions><desktop:Extension Category="windows.toastNotificationActivation"><desktop:ToastNotificationActivation ToastActivatorCLSID="{2}" /></desktop:Extension></Extensions></Application>
            <Application Id="None"/></Applications></Package>"#;
        assert_eq!((activator(m, "App"), activator(m, "Other"), activator(m, "None"), activator(m, "x"), activator("<", "x")), (Some("{2}"), Some("1"), None, None, None));
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
}
