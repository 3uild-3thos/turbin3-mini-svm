//! Step 1: read the corpus. One JSON object per line.
//!
//! A corpus with one bad line is rejected whole. Dropping the line and carrying on would
//! change the case count behind every score, and nobody would see it happen.

use std::{
    collections::BTreeMap,
    fmt, fs,
    path::{Path, PathBuf},
};

use svm_lab_record::{Case, Stage};

/// A loaded corpus, and the folder it came from (program paths in a case are relative to it).
#[derive(Debug)]
pub struct Corpus {
    pub cases: Vec<Case>,
    pub dir: PathBuf,
}

/// Why one line was rejected. Line numbers start at 1; line 0 means the file itself.
#[derive(Debug, PartialEq, Eq)]
pub struct LoadError {
    pub line: usize,
    pub reason: String,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

/// Parses corpus text. Blank lines are skipped. Every bad line is reported, not only the
/// first.
pub fn parse_corpus(text: &str) -> Result<Vec<Case>, Vec<LoadError>> {
    let mut cases: Vec<Case> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut errors = Vec::new();

    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        match Case::parse_line(line) {
            Err(reason) => errors.push(LoadError {
                line: number,
                reason,
            }),
            Ok(case) => {
                if let Some(first) = seen.insert(case.id.clone(), number) {
                    errors.push(LoadError {
                        line: number,
                        reason: format!("id {} is already used on line {first}", case.id),
                    });
                } else {
                    cases.push(case);
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(cases)
    } else {
        Err(errors)
    }
}

/// Reads and parses a corpus file.
pub fn load_corpus(path: &Path) -> Result<Corpus, Vec<LoadError>> {
    let text = fs::read_to_string(path).map_err(|e| {
        vec![LoadError {
            line: 0,
            reason: format!("can't read {}: {e}", path.display()),
        }]
    })?;
    let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    Ok(Corpus {
        cases: parse_corpus(&text)?,
        dir,
    })
}

impl Corpus {
    /// How many cases each stage has, for every stage, including the ones with none.
    pub fn count_per_stage(&self) -> BTreeMap<Stage, usize> {
        let mut counts: BTreeMap<Stage, usize> = Stage::ALL.iter().map(|s| (*s, 0)).collect();
        for case in &self.cases {
            *counts.entry(case.expected_stage).or_default() += 1;
        }
        counts
    }

    /// The counts as one printable line: `S1 2 · S1b 2 · … · total 19`.
    pub fn counts_line(&self) -> String {
        let parts: Vec<String> = self
            .count_per_stage()
            .iter()
            .map(|(stage, count)| format!("{stage} {count}"))
            .collect();
        format!("{} · total {}", parts.join(" · "), self.cases.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_lab_record::example_case;

    fn line(id: &str, stage: Stage) -> String {
        let mut case = example_case();
        case.id = id.into();
        case.expected_stage = stage;
        case.to_line()
    }

    #[test]
    fn every_case_loads_and_the_count_per_stage_is_known() {
        let text = [
            line("a", Stage::S2),
            String::new(),
            line("b", Stage::S2),
            line("c", Stage::S6),
        ]
        .join("\n");
        let corpus = Corpus {
            cases: parse_corpus(&text).unwrap(),
            dir: PathBuf::new(),
        };

        assert_eq!(corpus.cases.len(), 3, "the blank line is skipped");
        let counts = corpus.count_per_stage();
        assert_eq!(counts[&Stage::S2], 2);
        assert_eq!(counts[&Stage::S6], 1);
        assert_eq!(
            counts[&Stage::S1],
            0,
            "a stage with no cases is still listed"
        );
        assert_eq!(
            corpus.counts_line(),
            "S1 0 · S1b 0 · S2 2 · S3 0 · S4 0 · S5 0 · S5b 0 · S6 1 · S7 0 · S8 0 · total 3"
        );
    }

    #[test]
    fn a_malformed_line_is_rejected_with_its_line_number_and_the_reason() {
        let text = [
            line("a", Stage::S2),
            "{not json".into(),
            line("c", Stage::S6),
        ]
        .join("\n");
        let errors = parse_corpus(&text).unwrap_err();

        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].line, 2);
        assert!(errors[0].to_string().starts_with("line 2: "));
    }

    #[test]
    fn every_bad_line_is_reported_not_only_the_first() {
        let unknown_field = line("b", Stage::S2).replacen('{', r#"{"surprise":1,"#, 1);
        let text = ["nope".into(), line("a", Stage::S2), unknown_field].join("\n");
        let errors = parse_corpus(&text).unwrap_err();

        assert_eq!(errors.iter().map(|e| e.line).collect::<Vec<_>>(), [1, 3]);
        assert!(errors[1].reason.contains("surprise"));
    }

    #[test]
    fn the_same_id_twice_is_rejected() {
        let text = [line("a", Stage::S2), line("a", Stage::S6)].join("\n");
        let errors = parse_corpus(&text).unwrap_err();

        assert_eq!(errors[0].line, 2);
        assert!(errors[0].reason.contains("already used on line 1"));
    }

    #[test]
    fn a_missing_file_is_an_error_not_an_empty_corpus() {
        let errors = load_corpus(Path::new("/no/such/corpus.jsonl")).unwrap_err();
        assert_eq!(errors[0].line, 0);
        assert!(errors[0].reason.contains("can't read"));
    }
}
