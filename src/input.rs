#[derive(Debug, Default)]
pub struct TextInput {
    text: String,
    cursor: usize,
}

impl TextInput {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn insert(&mut self, c: char) {
        let i = self.byte_index(self.cursor);
        self.text.insert(i, c);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor -= 1;
        let i = self.byte_index(self.cursor);
        self.text.remove(i);
    }

    pub fn delete(&mut self) {
        if self.cursor < self.len() {
            let i = self.byte_index(self.cursor);
            self.text.remove(i);
        }
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextInput {
        let mut input = TextInput::default();
        s.chars().for_each(|c| input.insert(c));
        input
    }

    #[test]
    fn types_and_edits_in_middle() {
        let mut input = typed("helo");
        input.left();
        input.insert('l');
        assert_eq!(input.text(), "hello");
        assert_eq!(input.cursor(), 4);

        input.home();
        input.delete();
        input.end();
        input.backspace();
        assert_eq!(input.text(), "ell");
        assert_eq!(input.cursor(), 3);
    }

    #[test]
    fn handles_multibyte_chars() {
        let mut input = typed("zażółć");
        input.backspace();
        input.left();
        input.backspace();
        assert_eq!(input.text(), "zażł");
        assert_eq!(input.cursor(), 3);
    }

    #[test]
    fn bounds_are_safe() {
        let mut input = TextInput::default();
        input.backspace();
        input.delete();
        input.left();
        input.right();
        assert_eq!(input.text(), "");
        assert_eq!(input.cursor(), 0);
    }
}
