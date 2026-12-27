//! What this program asks and says, in the look of the bar it goes with. The window is `shellite_look::ask`.
use shellite_look::{Look, ask};
pub(crate) use shellite_look::ask::{Answer, Ask, Kind};
use windows_sys::Win32::Foundation::HWND;
use winrust_common::t;

pub(crate) const BIN: char = '\u{E74D}';
pub(crate) const WARNING: char = '\u{E7BA}';
pub(crate) const DONE: char = '\u{E73E}';

pub(crate) fn look() -> Look {
    let p = crate::ui::pal();
    Look { light: winrust_common::style::style().light(), bg: p.bg, line: p.line, hover: p.hover, active: p.active, accent: p.accent, text: p.text, dim: p.dim }
}
pub(crate) fn cancel() -> &'static str {
    t!("Отмена", "Cancel", ar: "إلغاء الأمر", ja: "キャンセル", pt: "Cancelar", zh: "取消", cs: "Zrušit", es: "Cancelar", de: "Abbrechen", fr: "Annuler", tr: "İptal", tw: "取消", ko: "취소", uk: "Скасувати", pl: "Anuluj")
}
pub(crate) fn delete() -> &'static str {
    t!("Удалить", "Delete", ar: "حذف", ja: "削除", pt: "Excluir", zh: "删除", cs: "Odstranit", es: "Eliminar", de: "Löschen", fr: "Supprimer", tr: "Sil", tw: "刪除", ko: "삭제", uk: "Видалити", pl: "Usuń")
}
pub(crate) fn show(h: HWND, a: &Ask) -> Answer { ask::ask(h as isize, look(), crate::ui::ui_face(), a) }

/// `text` holds the question and, after it, what there is to know about it.
pub(crate) fn sure(h: HWND, text: &str, yes: &str, glyph: char, grave: bool) -> bool {
    let (head, more) = split(text);
    // What cannot be taken back is not what Enter means.
    let a = Ask { head, text: more, glyph: Some(glyph), grave, buttons: &[(yes, if grave { Kind::Danger } else { Kind::Main }), (cancel(), Kind::Normal)], first: usize::from(grave), ..Default::default() };
    show(h, &a).button == Some(0)
}
/// Only says something.
pub(crate) fn tell(h: HWND, text: &str, glyph: char, grave: bool) {
    let (head, more) = text.split_once('\n').map_or((text, ""), |(a, b)| (a, b.trim_start()));
    show(h, &Ask { head, text: more, glyph: Some(glyph), grave, buttons: &[(t!("ОК", "OK", ar: "موافق", zh: "确定", tw: "確定", ko: "확인", tr: "Tamam"), Kind::Main)], ..Default::default() });
}
/// The first sentence that asks, and the rest.
fn split(text: &str) -> (&str, &str) {
    let end = text.char_indices().find(|(_, c)| matches!(c, '?' | '？' | '؟')).map(|(i, c)| i + c.len_utf8()).unwrap_or(text.len());
    (&text[..end], text[end..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_and_the_rest() {
        assert_eq!(split("Empty the bin (3)? This cannot be undone."), ("Empty the bin (3)?", "This cannot be undone."));
        assert_eq!(split("清空回收站（3 个项目）？此操作无法撤消。"), ("清空回收站（3 个项目）？", "此操作无法撤消。"));
        assert_eq!(split("¿Seguro que quieres mover \"a.txt\"?"), ("¿Seguro que quieres mover \"a.txt\"?", ""));
        assert_eq!(split("Nothing"), ("Nothing", ""));
    }
}
