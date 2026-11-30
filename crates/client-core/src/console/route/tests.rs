use super::*;
use crate::testing::here;

#[test]
fn text_is_written_in_the_prompt_there_and_goes_to_the_console_s_program_there() {
    use Typed::*;
    // area -> where text goes
    let table = [
        (Area::Prompt, Prompt),
        (Area::Console, Program),
        (Area::Sidebar, Nowhere),
        (Area::Details, Nowhere),
    ];
    for (area, want) in table {
        assert_eq!(typed_into(area), want, "{area:?}");
    }
}

#[test]
fn a_key_is_looked_up_where_the_keys_are_and_only_globally_while_they_pass_on() {
    use Context::*;
    let session = Tab::Driven(here(), "s".into());
    let viewer = Tab::Viewer(here(), "/a.png".into());
    let draft = Tab::draft(here(), "/w");
    // (area, shown, passing, windowing, inserting) -> contexts
    type Case<'a> = (Area, Option<&'a Tab>, bool, bool, bool, Vec<Context>);
    let table: [Case; 10] = [
        (
            Area::Sidebar,
            Some(&session),
            false,
            false,
            false,
            vec![Tree, Global],
        ),
        (
            Area::Details,
            Some(&session),
            false,
            false,
            false,
            vec![Details, Tree, Global],
        ),
        (
            Area::Console,
            Some(&session),
            false,
            false,
            false,
            vec![Conversation, Global],
        ),
        (
            Area::Console,
            Some(&viewer),
            false,
            false,
            false,
            vec![Viewer, Global],
        ),
        (
            Area::Console,
            Some(&session),
            true,
            false,
            false,
            vec![Global],
        ),
        (
            Area::Console,
            Some(&session),
            false,
            true,
            false,
            vec![Global],
        ),
        (
            Area::Prompt,
            Some(&session),
            false,
            false,
            false,
            vec![Prompt, Global],
        ),
        (
            Area::Prompt,
            Some(&session),
            false,
            false,
            true,
            vec![Prompt],
        ),
        (
            Area::Prompt,
            Some(&draft),
            false,
            false,
            true,
            vec![Draft, Prompt],
        ),
        (
            Area::Console,
            None,
            false,
            false,
            false,
            vec![Draft, Console, Global],
        ),
    ];
    for (area, shown, passing, windowing, inserting, want) in table {
        assert_eq!(
            contexts(area, shown, passing, windowing, inserting),
            want,
            "{area:?} {shown:?} {passing} {windowing} {inserting}"
        );
    }
    assert_eq!(help_contexts(Area::Console, None), vec![Console, Global]);
}

#[test]
fn the_footer_names_what_the_keys_do_where_they_are() {
    let session = Tab::Driven(here(), "s".into());
    let shell = Tab::Terminal(here(), 1);
    let viewer = Tab::Viewer(here(), "/a.png".into());
    let at = |area, shown| Footing {
        picking: false,
        area,
        shown,
        direct: false,
        reading: None,
        prompt: ("insert", "INSERT"),
        repeating: false,
    };
    let cases = [
        (
            Footing {
                picking: true,
                ..at(Area::Console, Some(&session))
            },
            ("PICK", "normal"),
        ),
        (
            Footing {
                repeating: true,
                ..at(Area::Prompt, Some(&session))
            },
            ("REPEAT", "pass"),
        ),
        (
            Footing {
                repeating: true,
                ..at(Area::Sidebar, None)
            },
            ("REPEAT", "pass"),
        ),
        (
            Footing {
                direct: true,
                ..at(Area::Console, Some(&session))
            },
            ("DIRECT", "pass"),
        ),
        (at(Area::Console, Some(&shell)), ("PASS", "pass")),
        (
            Footing {
                reading: Some("normal"),
                ..at(Area::Console, Some(&session))
            },
            ("READ", "normal"),
        ),
        (
            Footing {
                reading: Some("normal"),
                ..at(Area::Console, Some(&shell))
            },
            ("READ", "normal"),
        ),
        (
            Footing {
                reading: Some("visual"),
                ..at(Area::Console, Some(&session))
            },
            ("VISUAL", "normal"),
        ),
        (at(Area::Console, Some(&viewer)), ("VIEWER", "normal")),
        (at(Area::Console, Some(&session)), ("CONSOLE", "normal")),
        (at(Area::Prompt, Some(&session)), ("INSERT", "insert")),
        (at(Area::Sidebar, None), ("TREE", "normal")),
        (at(Area::Details, None), ("DETAILS", "normal")),
    ];
    for (footing, (word, class)) in cases {
        assert_eq!(footing.mode(), (word.to_string(), class), "{footing:?}");
    }
}
