use super::{character_options, name_options, ranked};

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn ranks_prefix_matches_before_the_limit_is_applied() {
    let names = strings(&["Alley cat", "Bobcat", "Cat", "Dog"]);

    assert_eq!(name_options(&names, &[], "cat", 2), ["Cat", "Alley cat"]);
}

#[test]
fn matches_unicode_case_and_composition_and_skips_selected_names() {
    let names = strings(&["Straße", "Ёлка", "Pokémon"]);

    assert_eq!(name_options(&names, &[], "STRASSE", 10), ["Straße"]);
    assert_eq!(name_options(&names, &[], "ёлк", 10), ["Ёлка"]);
    assert_eq!(name_options(&names, &[], "poke\u{301}", 10), ["Pokémon"]);
    assert!(name_options(&names, &strings(&["ЁЛКА"]), "ёлк", 10).is_empty());
}

#[test]
fn offers_characters_of_chosen_copyrights_by_character_name() {
    let characters = vec![
        ("Alice".to_owned(), "Wonderland".to_owned()),
        ("Alice".to_owned(), "Other".to_owned()),
        ("Hatter".to_owned(), "Wonderland".to_owned()),
    ];
    let chosen = strings(&["wonderland"]);

    assert_eq!(
        character_options(&characters, &chosen, &[], "ali", 10),
        ["Alice (Wonderland)"]
    );
    assert!(character_options(&characters, &chosen, &[], "wonder", 10).is_empty());
    assert!(
        character_options(
            &characters,
            &chosen,
            &strings(&["Alice (Wonderland)"]),
            "ali",
            10
        )
        .is_empty()
    );
}

#[test]
fn keeps_input_order_inside_each_rank() {
    let values = ranked(["xab", "ab 2", "ab 1", "yab"], "ab", |value| value);

    assert_eq!(values, ["ab 2", "ab 1", "xab", "yab"]);
}
