use ore_core::{Flags, NewMessage, fixture};

use super::*;

/// The demo with `count` more messages in an inbox, a minute apart, all newer than its own.
fn crowded(count: usize) -> MailStore {
    let mut store = fixture::demo();
    let newest = store.message(all(&store)[0]).unwrap().received;
    for n in 1..=count {
        let message = NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            from: Address::new("Mali Report", "mali@ore.example"),
            to: vec![Address::new("Nok Chaiyo", "nok@ore.example")],
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: Vec::new(),
            subject: format!("Daily report {n}"),
            preview: String::new(),
            received: Timestamp::from_second(newest.as_second() + 60 * i64::try_from(n).unwrap()).unwrap(),
            flags: Flags::default(),
            message_id: Some(format!("report-{n}@ore.example")),
            in_reply_to: None,
            references: Vec::new(),
            thread_hint: None,
            size: None,
            attachments: Default::default(),
            list_id: None,
            category: ore_core::Category::Primary,
        };
        store.ingest(message).unwrap();
    }
    store
}

fn now() -> Timestamp {
    fixture::DAY0
}

/// Every message outside Trash and Junk, newest first.
fn all(store: &MailStore) -> Vec<MessageId> {
    store.messages_in(Scope::AllMail).to_vec()
}

/// A message of a conversation that has several.
fn in_a_conversation(store: &MailStore) -> MessageId {
    all(store).into_iter().find(|&id| store.conversation(id).len() > 1).expect("the demo has a conversation")
}

fn found(store: &MailStore, source: &Source) -> Found {
    source.found(store, now(), &TimeZone::UTC)
}

fn oldest_first(store: &MailStore, messages: &[MessageId]) -> bool {
    messages.is_sorted_by_key(|&id| store.message(id).map(|message| message.received))
}

#[test]
fn a_conversation_gives_its_messages_oldest_first() {
    let store = fixture::demo();
    let open = in_a_conversation(&store);
    let found = found(&store, &Source::Conversation(open));
    assert_eq!(found.messages, store.conversation(open));
    assert_eq!(found.of, found.messages.len());
    assert!(oldest_first(&store, &found.messages));
}

#[test]
fn a_conversation_is_called_by_its_subject() {
    let store = fixture::demo();
    let open = in_a_conversation(&store);
    let subject = store.message(open).unwrap().display_subject().to_owned();
    assert_eq!(Source::Conversation(open).title(&store), subject);
}

#[test]
fn mail_with_someone_is_what_they_sent_and_were_sent() {
    let store = fixture::demo();
    let person = store.message(in_a_conversation(&store)).unwrap().from.clone();
    let source = Source::Person(person.clone());
    let found = found(&store, &source);
    assert!(!found.messages.is_empty());
    assert!(oldest_first(&store, &found.messages));
    for &id in &found.messages {
        let message = store.message(id).unwrap();
        let with = message.from.is(&person.email)
            || message.to.iter().chain(&message.cc).any(|address| address.is(&person.email));
        assert!(with, "{} isn't mail with {}", message.subject, person.email);
        assert!(!store.is_draft(id));
    }
    assert_eq!(source.title(&store), format!("Mail with {}", person.display_name()));
}

#[test]
fn a_search_finds_what_the_search_field_would_without_drafts() {
    let store = fixture::demo();
    let subject = store.message(in_a_conversation(&store)).unwrap().display_subject().to_owned();
    let word = subject.split_whitespace().find(|word| word.chars().count() > 3).expect("a word to look for");
    let found = found(&store, &Source::Search(word.to_owned()));
    assert!(!found.messages.is_empty());
    let expected = store.search(
        &SearchQuery::parse(word),
        Scope::AllMail,
        now(),
        &TimeZone::UTC,
        &BodyHits::default(),
        ServerHits::default(),
    );
    let expected = expected.into_iter().filter(|&id| !store.is_draft(id)).count();
    assert_eq!(found.of, expected);
    assert_eq!(Source::Search(format!("  {word} ")).title(&store), format!("“{word}”"));
}

#[test]
fn a_search_for_nothing_finds_nothing() {
    let store = fixture::demo();
    assert_eq!(found(&store, &Source::Search("   ".to_owned())), Found::default());
}

#[test]
fn a_source_with_too_many_gives_its_newest() {
    let store = crowded(MOST_OF_A_SOURCE);
    let messages = all(&store);
    assert!(messages.len() > MOST_OF_A_SOURCE);
    let found = found(&store, &Source::Messages { title: "Everything".to_owned(), messages: messages.clone() });
    assert_eq!(found.of, messages.len());
    assert_eq!(found.messages.len(), MOST_OF_A_SOURCE);
    assert!(oldest_first(&store, &found.messages));
    let newest = store.message(messages[0]).unwrap().received;
    assert_eq!(store.message(*found.messages.last().unwrap()).unwrap().received, newest);
}

#[test]
fn the_newest_mail_is_the_latest_conversations_each_once() {
    let store = crowded(MOST_OF_A_SOURCE);
    let Some(Source::Messages { title, messages }) = Source::newest(&store, Scope::AllInboxes) else {
        panic!("the inboxes have mail")
    };
    assert_eq!(title, "Newest in All Inboxes");
    assert_eq!(messages.len(), MOST_OF_A_SOURCE);
    assert!(oldest_first(&store, &messages));
    assert_eq!(messages.last(), store.messages_in(Scope::AllInboxes).first(), "the newest is among them");

    let store = fixture::demo();
    let Some(Source::Messages { messages, .. }) = Source::newest(&store, Scope::AllInboxes) else {
        panic!("the demo has mail")
    };
    let mut threads: Vec<_> = messages.iter().map(|&id| store.message(id).unwrap().thread).collect();
    let all = threads.len();
    threads.sort_unstable();
    threads.dedup();
    assert_eq!(threads.len(), all, "a conversation by one message");
    assert_eq!(Source::newest(&MailStore::new(), Scope::AllInboxes), None, "no mail, nothing to read");
}

#[test]
fn messages_gone_from_the_store_are_left_out() {
    let store = fixture::demo();
    let kept = all(&store)[0];
    let source = Source::Messages { title: "Two".to_owned(), messages: vec![kept, MessageId(u64::MAX)] };
    assert_eq!(found(&store, &source).messages, vec![kept]);
}

#[test]
fn a_message_keeps_the_number_it_first_got() {
    let mut numbers = Numbers::default();
    assert_eq!(numbers.of(MessageId(7)), 1);
    assert_eq!(numbers.of(MessageId(9)), 2);
    assert_eq!(numbers.of(MessageId(7)), 1);
    assert_eq!(numbers.message(2), Some(MessageId(9)));
    assert_eq!(numbers.message(0), None);
    assert_eq!(numbers.message(3), None);
    let kept: Numbers = numbers.messages().iter().copied().collect();
    assert_eq!(kept, numbers);
}

#[test]
fn numbers_stay_as_mail_is_added_and_taken_out() {
    let store = fixture::demo();
    let open = in_a_conversation(&store);
    let person = store.message(open).unwrap().from.clone();
    let mut numbers = Numbers::default();
    let conversation = [Source::Conversation(open)];
    let first = read(&store, &conversation, &mut numbers, now(), &TimeZone::UTC);
    let both = [Source::Person(person), Source::Conversation(open)];
    let second = read(&store, &both, &mut numbers, now(), &TimeZone::UTC);
    for (number, message) in first.groups[0].messages.iter().copied() {
        let again = second.groups.iter().flat_map(|group| &group.messages).find(|(_, id)| *id == message);
        assert_eq!(again, Some(&(number, message)));
    }
}

#[test]
fn a_message_two_sources_give_is_read_once() {
    let store = fixture::demo();
    let open = in_a_conversation(&store);
    let person = store.message(open).unwrap().from.clone();
    let sources = [Source::Conversation(open), Source::Person(person)];
    let reading = read(&store, &sources, &mut Numbers::default(), now(), &TimeZone::UTC);
    let mut seen: Vec<MessageId> = reading.messages().collect();
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count);
    assert_eq!(reading.groups.len(), 2);
    assert!(!reading.is_empty());
    // The person's group says how much of their mail it gives, what the conversation gave first
    // among it, though each message is written out once.
    let [conversation, person] = &reading.groups[..] else { unreachable!() };
    assert_eq!(conversation.given, conversation.messages.len());
    assert!(person.given > person.messages.len(), "their messages of the conversation are among it");
    assert!(person.given <= person.of);

    // And the model is told where the rest of it is.
    let (here, above) = (person.messages.len(), person.given - person.messages.len());
    let brief = brief(&store, &reading, |_| String::new(), |_| String::new());
    let heading =
        format!("## {} ({here} message{} here, {above} above)", person.title, if here == 1 { "" } else { "s" });
    assert!(brief.text.contains(&heading), "{heading}: {}", brief.text);
}

#[test]
fn one_conversation_by_two_of_its_messages_is_one_source() {
    let store = fixture::demo();
    let conversation = store.conversation(in_a_conversation(&store));
    let (first, last) = (conversation[0], *conversation.last().unwrap());
    assert!(Source::Conversation(first).is_same(&Source::Conversation(last), &store));
    let other = all(&store).into_iter().find(|id| !conversation.contains(id)).unwrap();
    assert!(!Source::Conversation(first).is_same(&Source::Conversation(other), &store));
    let ada = Source::Person(Address::new("Ada", "ada@example.com"));
    assert!(ada.is_same(&Source::Person(Address::email(" ADA@example.com")), &store));
    assert!(Source::Search("Invoice ".to_owned()).is_same(&Source::Search("invoice".to_owned()), &store));
    assert!(!ada.is_same(&Source::Search("ada".to_owned()), &store));
}

#[test]
fn a_brief_writes_each_message_under_its_number() {
    let store = fixture::demo();
    let open = in_a_conversation(&store);
    let sources = [Source::Conversation(open)];
    let reading = read(&store, &sources, &mut Numbers::default(), now(), &TimeZone::UTC);
    let brief = brief(&store, &reading, |_| "5 Dec 2026".to_owned(), |message| format!("Body of {}", message.id.0));
    assert_eq!(brief.left_out, 0);
    let count = reading.groups[0].messages.len();
    let subject = store.message(open).unwrap().display_subject();
    assert!(brief.text.starts_with(&format!("## {subject} ({count} messages)\n\n[1] From: ")), "{}", brief.text);
    for (number, id) in &reading.groups[0].messages {
        assert!(brief.text.contains(&format!("[{number}] From: ")));
        assert!(brief.text.contains(&format!("\n\nBody of {}", id.0)));
    }
    assert!(brief.text.contains("Date: 5 Dec 2026\nSubject: "));
}

#[test]
fn a_brief_says_which_messages_are_the_persons_own() {
    let store = fixture::demo();
    let sent = store.messages_in(Scope::AllSent)[0];
    let source = Source::Messages { title: "Sent".to_owned(), messages: vec![sent] };
    let reading = read(&store, &[source], &mut Numbers::default(), now(), &TimeZone::UTC);
    let brief = brief(&store, &reading, |_| String::new(), |_| String::new());
    assert!(brief.text.contains("(the person you are helping)"), "{}", brief.text);
    assert!(brief.text.starts_with("## Sent (1 message)"));
}

#[test]
fn a_brief_with_too_much_leaves_out_the_oldest_and_counts_them() {
    let store = crowded(MOST_OF_A_SOURCE);
    let messages = all(&store);
    let source = Source::Messages { title: "Everything".to_owned(), messages };
    let reading = read(&store, &[source], &mut Numbers::default(), now(), &TimeZone::UTC);
    let long = "word ".repeat(4_000);
    let brief = brief(&store, &reading, |_| String::new(), |_| long.clone());
    assert!(brief.left_out > 0);
    assert!(brief.text.chars().count() <= MOST_MAIL + 200);
    let read = MOST_OF_A_SOURCE - brief.left_out;
    assert!(read > 1);
    assert!(brief.text.starts_with(&format!("## Everything (the newest {read} of ")), "{}", &brief.text[..80]);
    // The newest is in, the oldest out.
    let (oldest, _) = reading.groups[0].messages[0];
    let (newest, _) = *reading.groups[0].messages.last().unwrap();
    assert!(brief.text.contains(&format!("[{newest}] From: ")));
    assert!(!brief.text.contains(&format!("[{oldest}] From: ")));
}

#[test]
fn sources_share_what_a_model_reads() {
    let store = fixture::demo();
    let messages = all(&store);
    let (first, second) = messages.split_at(messages.len() / 2);
    let sources = [
        Source::Messages { title: "Newer".to_owned(), messages: first.to_vec() },
        Source::Messages { title: "Older".to_owned(), messages: second.to_vec() },
    ];
    let reading = read(&store, &sources, &mut Numbers::default(), now(), &TimeZone::UTC);
    let long = "word ".repeat(4_000);
    let brief = brief(&store, &reading, |_| String::new(), |_| long.clone());
    assert!(brief.text.contains("## Newer ("));
    assert!(brief.text.contains("## Older ("));
}

#[test]
fn a_long_message_keeps_its_start_and_its_end() {
    let store = fixture::demo();
    let one = all(&store)[0];
    let source = Source::Messages { title: "One".to_owned(), messages: vec![one] };
    let reading = read(&store, &[source], &mut Numbers::default(), now(), &TimeZone::UTC);
    let long = format!("START {} END", "middle ".repeat(5_000));
    let brief = brief(&store, &reading, |_| String::new(), |_| long.clone());
    assert!(brief.text.contains("START"));
    assert!(brief.text.ends_with("END"));
    assert!(brief.text.contains("left out"));
    assert!(brief.text.chars().count() < MOST_OF_ONE + 500);
}

/// A PDF the demo's mail carries, as a source.
fn a_file(store: &MailStore) -> (Source, GivenFile) {
    let file = files::offered(store, all(store)).into_iter().find(|file| file.name == "sync-notes.pdf").unwrap();
    (file.source(), file)
}

#[test]
fn a_file_is_called_by_its_name_and_gives_no_messages() {
    let store = fixture::demo();
    let (source, file) = a_file(&store);
    assert_eq!(source.title(&store), "sync-notes.pdf");
    assert_eq!(source.file(&store), Some(file));
    assert_eq!(found(&store, &source), Found::default());
    assert_eq!(Source::Conversation(in_a_conversation(&store)).file(&store), None);
}

#[test]
fn a_file_is_the_same_as_itself_alone() {
    let store = fixture::demo();
    let (source, file) = a_file(&store);
    assert!(source.is_same(&file.source(), &store));
    assert!(!source.is_same(&Source::File { message: file.message, part: "9.9".to_owned() }, &store));
    assert!(!source.is_same(&Source::Conversation(file.message), &store));
}

#[test]
fn files_are_read_beside_the_mail_and_make_no_group() {
    let store = fixture::demo();
    let (source, file) = a_file(&store);
    let sources = [Source::Conversation(file.message), source.clone()];
    let reading = read(&store, &sources, &mut Numbers::default(), now(), &TimeZone::UTC);
    assert_eq!(reading.groups.len(), 1);
    assert_eq!(reading.files, vec![file]);
    let files_alone = read(&store, &[source], &mut Numbers::default(), now(), &TimeZone::UTC);
    assert!(files_alone.groups.is_empty() && !files_alone.is_empty());
}
