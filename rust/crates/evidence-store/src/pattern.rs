use crate::{CodeBody, CodePattern, StoreError, Workspace};
use rusqlite::TransactionBehavior;

impl CodePattern {
    pub(crate) fn matches(&self, code: &str) -> bool {
        code.strip_prefix(&self.prefix).is_some_and(|body| {
            !body.is_empty()
                && body.bytes().all(|b| match self.body {
                    CodeBody::Digits => b.is_ascii_digit(),
                    CodeBody::Alphanumeric => b.is_ascii_alphanumeric(),
                })
        })
    }

    /// A token that starts like a code, in any case, and has no body or one with digits.
    /// Other words such as `po-box` or `Expo-2026` stay searchable.
    pub(crate) fn resembles(&self, token: &str) -> bool {
        let n = self.prefix.len();
        self.prefix.ends_with(['-', '_'])
            && token
                .get(..n)
                .is_some_and(|head| head.eq_ignore_ascii_case(&self.prefix))
            && (token.len() == n || token[n..].chars().any(char::is_numeric))
    }

    pub(crate) fn encoded(&self) -> Result<String, StoreError> {
        if self.prefix.is_empty() {
            return Err(StoreError::Invalid("code prefix must not be empty".into()));
        }
        if !self
            .prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(StoreError::Invalid("code prefix".into()));
        }
        let body = match self.body {
            CodeBody::Digits => "digits",
            CodeBody::Alphanumeric => "alphanumeric",
        };
        Ok(format!("{body}:{}", self.prefix))
    }
}

impl Workspace {
    /// Retain matching postings across all revisions. Omitted codes are not reconstructed.
    pub fn change_code_pattern(&mut self, new_pattern: CodePattern) -> Result<usize, StoreError> {
        let tx = self
            .writer
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let encoded = new_pattern.encoded()?;
        let mut removed = 0;
        // Page by distinct code so removing earlier entries cannot skip later ones.
        // Finish each SELECT before mutating its table.
        {
            let mut select =
                tx.prepare("SELECT DISTINCT code FROM codes WHERE code>? ORDER BY code LIMIT 256")?;
            let mut delete = tx.prepare("DELETE FROM codes WHERE code=?")?;
            let mut after = String::new();
            loop {
                let page = select
                    .query_map([&after], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let Some(last) = page.last() else { break };
                for code in &page {
                    if !new_pattern.matches(code) {
                        removed += delete.execute([code])?;
                    }
                }
                after.clone_from(last);
            }
        }
        tx.execute(
            "INSERT INTO meta(key,value) VALUES ('code_pattern',?)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [encoded],
        )?;
        tx.commit()?;
        self.invalidate_queries();
        self.config.code_pattern = Some(new_pattern);
        Ok(removed)
    }
}

#[test]
fn rejects_empty_prefix() {
    let pattern = CodePattern {
        prefix: String::new(),
        body: CodeBody::Digits,
    };
    let error = pattern.encoded().unwrap_err();
    assert!(
        matches!(error, StoreError::Invalid(message) if message == "code prefix must not be empty")
    );
}
