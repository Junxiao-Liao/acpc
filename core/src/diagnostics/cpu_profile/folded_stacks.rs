use std::collections::BTreeMap;

use super::SampledStack;

#[derive(Default)]
struct Call<'a> {
    called: BTreeMap<&'a str, Self>,
    own_samples: u64,
    all_samples: u64,
}

pub(super) fn folded_stacks(stacks: &[SampledStack], most_bytes: usize) -> String {
    let mut threads: BTreeMap<&str, Call<'_>> = BTreeMap::new();
    for stack in stacks {
        threads
            .entry(&stack.thread)
            .or_default()
            .add(&stack.frames, stack.samples);
    }
    let most_samples = stacks.iter().map(|stack| stack.samples).sum::<u64>();
    let mut fewest_samples = 1;
    loop {
        let mut lines = String::new();
        for (thread, calls) in &threads {
            calls.write_lines(thread, fewest_samples, &mut lines);
        }
        if lines.len() <= most_bytes || fewest_samples > most_samples {
            return lines;
        }
        fewest_samples *= 2;
    }
}

impl<'a> Call<'a> {
    fn add(&mut self, frames: &'a [String], samples: u64) {
        self.all_samples += samples;
        let mut call = self;
        for name in frames {
            call = call.called.entry(name).or_default();
            call.all_samples += samples;
        }
        call.own_samples += samples;
    }

    fn write_lines(&self, path: &str, fewest_samples: u64, lines: &mut String) {
        let (shown, merged): (Vec<_>, Vec<_>) = self
            .called
            .iter()
            .partition(|(_, call)| call.all_samples >= fewest_samples);
        let samples =
            self.own_samples + merged.iter().map(|(_, call)| call.all_samples).sum::<u64>();
        if samples > 0 {
            lines.push_str(&format!("{path} {samples}\n"));
        }
        for (name, call) in shown {
            call.write_lines(&format!("{path};{name}"), fewest_samples, lines);
        }
    }
}
