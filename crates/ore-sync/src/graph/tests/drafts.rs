//! A draft written, thrown away and written again in Ore while other devices write on in the copies of it
//! Outlook keeps, send them and delete them, in orders drawn at random, answers lost on the way. Once all has
//! settled, Outlook has what was written last here and what was written last on each other device, each once and
//! nothing else, Ore has the same, and what was sent elsewhere is no draft anywhere. A run that ends otherwise
//! says the seed it was drawn from and what happened in it.

use std::collections::BTreeSet;
use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::DraftId;
use ore_mime::message::ParsedMessage;
use ore_net::{FetchError, Method};

use crate::dice::Dice;
use crate::graph::testing::in_step::InStep;
use crate::graph::testing::{Dropped, Failure, Graph};

struct Run {
    graph: Arc<Graph>,
    ore: InStep,
    /// How many texts were written, each its own.
    written: usize,
    /// What the draft here says, none once it was thrown away, or another device made something else of it.
    here: Option<String>,
    /// What other devices wrote in drafts.
    there: BTreeSet<String>,
    /// What other devices sent.
    sent: BTreeSet<String>,
    /// What happened, in order.
    log: Vec<String>,
}

impl Run {
    fn new(dice: &mut Dice) -> Self {
        let graph = Graph::new();
        graph.answer_sparingly();
        graph.drop_of_drafts(dice.one_of(&[&[][..], &[Dropped::DraftId]]));
        let ore = InStep::with(&graph);
        Self { graph, ore, written: 0, here: None, there: BTreeSet::new(), sent: BTreeSet::new(), log: Vec::new() }
    }

    fn step(&mut self, dice: &mut Dice) {
        match dice.below(10) {
            0..=2 => self.change_here(dice),
            3 | 4 => self.change_there(dice),
            5 => self.trouble(dice),
            6 => {
                self.log.push("Ore asks what changed".to_owned());
                self.ore.refresh();
            }
            7 => self.ore.now += SignedDuration::from_secs(20),
            _ => {
                self.log.push("Ore hands over".to_owned());
                self.ore.hands_over();
            }
        }
    }

    fn text(&mut self) -> String {
        self.written += 1;
        format!("Text {}.", self.written)
    }

    fn change_here(&mut self, dice: &mut Dice) {
        if dice.below(4) == 0 {
            self.log.push("here: thrown away".to_owned());
            self.ore.store.discard_draft(&DraftId::new("D-1"), None, self.ore.now);
            self.here = None;
            return;
        }
        let text = self.text();
        self.log.push(format!("here: {text}"));
        self.ore.writes(&text);
        self.here = Some(text);
    }

    /// Another device does something with one of the drafts Outlook has. One Ore has yet to hear of was made as
    /// long before as it takes a person to get to that device.
    fn change_there(&mut self, dice: &mut Dice) {
        let drafts = self.graph.ids_in("f-drafts");
        if drafts.is_empty() {
            return;
        }
        let id = dice.one_of(&drafts).clone();
        let was = self.said(&id);
        let is_here = self.ore.id(&id).is_some();
        if !is_here {
            self.ore.now += SignedDuration::from_mins(2);
        }
        self.graph.turn_to(self.ore.now);
        match dice.below(5) {
            // Changed so before Ore heard of it, it passes for one written on.
            0 if is_here => {
                self.log.push(format!("there: {id}, {was}, changed by Exchange, saying the same"));
                self.graph.touch(&id);
                return;
            }
            // Deleted before Ore heard of it, it is made again.
            1 if is_here => {
                self.log.push(format!("there: {id}, {was}, deleted"));
                self.graph.delete(&id);
            }
            2 => {
                self.log.push(format!("there: {id}, {was}, sent"));
                self.graph.send_elsewhere(&id);
                self.sent.insert(was.clone());
            }
            _ => {
                let text = self.text();
                self.log.push(format!("there: {id}, {was}, now says {text}"));
                let source = String::from_utf8(self.graph.source_of(&id).unwrap()).unwrap();
                self.graph.rewrite(&id, source.replace(&was, &text).as_bytes());
                self.there.insert(text);
            }
        }
        self.there.remove(&was);
        self.here.take_if(|here| *here == was);
    }

    /// Outlook fails at one thing.
    fn trouble(&mut self, dice: &mut Dice) {
        let lost = || Failure::cut_off(FetchError::Unanswered("reset".to_owned())).times(1);
        let (what, failure) = match dice.below(4) {
            0 => ("the answer to a draft made", lost().by(Method::Post).at("/mailFolders").though_done()),
            1 => ("a draft on its way", lost().by(Method::Post).at("/mailFolders")),
            2 => ("the answer to a batch", lost().at("$batch").though_done()),
            _ => ("a deleting", Failure::refusing(500, "ErrorInternalServerError").by(Method::Delete).times(2)),
        };
        self.log.push(format!("lost: {what}"));
        self.graph.fail(failure);
    }

    /// Lets all that is due be done, until there is nothing more.
    fn settle(&mut self) {
        self.graph.heal();
        for _ in 0..6 {
            self.ore.now += SignedDuration::from_mins(5);
            self.ore.refresh();
        }
    }

    /// What message `id` says at Outlook.
    fn said(&self, id: &str) -> String {
        let source = self.graph.source_of(id).unwrap();
        ParsedMessage::parse(&source).body().text.clone().unwrap().trim().to_owned()
    }

    /// Each message in `folder` at Outlook, by its name, and what it says.
    fn held(&self, folder: &str) -> Vec<(String, String)> {
        let mut held: Vec<_> = self.graph.ids_in(folder).into_iter().map(|id| (id.clone(), self.said(&id))).collect();
        held.sort();
        held
    }

    fn differences(&self) -> Vec<String> {
        let texts = |held: Vec<(String, String)>| {
            let mut texts: Vec<String> = held.into_iter().map(|(_, text)| text).collect();
            texts.sort();
            texts
        };
        let mut differ = Vec::new();
        let (here, there) = (self.ore.drafts(), self.held("f-drafts"));
        if here != there {
            differ.push(format!("the drafts here are {here:?}, and at Outlook {there:?}"));
        }
        let meant: BTreeSet<&String> = self.there.iter().chain(&self.here).collect();
        let drafts = texts(there);
        if !drafts.iter().eq(meant.iter().copied()) {
            differ.push(format!("the drafts were to say {meant:?}, and say {drafts:?}"));
        }
        let sent = texts(self.held("f-sentitems"));
        if !sent.iter().eq(&self.sent) {
            differ.push(format!("{:?} was sent, and in Sent is {sent:?}", self.sent));
        }
        differ
    }
}

#[test]
fn a_draft_written_at_both_ends_loses_nothing_and_leaves_nothing_behind() {
    for seed in 1..=150 {
        let mut dice = Dice::of(seed);
        let mut run = Run::new(&mut dice);
        for _ in 0..30 {
            run.step(&mut dice);
        }
        run.settle();
        assert_eq!(run.differences(), [""; 0], "seed {seed}:\n{}", run.log.join("\n"));
    }
}
