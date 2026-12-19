import codecs
import unicodedata


class TerminalScreen:
    def __init__(self, rows=32, cols=110):
        self.rows = rows
        self.cols = cols
        self.grid = [[" "] * cols for _ in range(rows)]
        self.bg_grid = [[None] * cols for _ in range(rows)]
        self.current_bg = None
        self.row = 0
        self.col = 0
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.pending = ""

    def feed(self, data):
        self.pending += self.decoder.decode(data)
        self._parse_ready()

    def text(self):
        return "\n".join("".join(row).rstrip() for row in self.grid)

    def lines(self):
        return ["".join(row).rstrip() for row in self.grid]

    def resize(self, rows, cols):
        old = self.grid
        old_bg = self.bg_grid
        self.rows = rows
        self.cols = cols
        self.grid = [[" "] * cols for _ in range(rows)]
        self.bg_grid = [[None] * cols for _ in range(rows)]
        for row in range(min(rows, len(old))):
            for col in range(min(cols, len(old[row]))):
                self.grid[row][col] = old[row][col]
                self.bg_grid[row][col] = old_bg[row][col]
        self.row = min(self.row, rows - 1)
        self.col = min(self.col, cols - 1)

    def _parse_ready(self):
        while self.pending:
            if not self.pending.startswith("\x1b"):
                end = self.pending.find("\x1b")
                if end < 0:
                    end = len(self.pending)
                self._write_text(self.pending[:end])
                self.pending = self.pending[end:]
                continue
            if len(self.pending) < 2:
                return
            introducer = self.pending[1]
            if introducer == "[":
                final_index = None
                for index in range(2, len(self.pending)):
                    if "@" <= self.pending[index] <= "~":
                        final_index = index
                        break
                if final_index is None:
                    return
                sequence = self.pending[2:final_index]
                final = self.pending[final_index]
                self._handle_csi(sequence, final)
                self.pending = self.pending[final_index + 1:]
                continue
            if introducer == "]":
                bell = self.pending.find("\x07", 2)
                escape_end = self.pending.find("\x1b\\", 2)
                ends = [idx for idx in (bell, escape_end) if idx >= 0]
                if not ends:
                    return
                end = min(ends)
                consume = end + (2 if end == escape_end else 1)
                self.pending = self.pending[consume:]
                continue
            if introducer in "()#":
                if len(self.pending) < 3:
                    return
                self.pending = self.pending[3:]
                continue
            self.pending = self.pending[2:]

    def _write_text(self, text):
        for ch in text:
            if ch == "\r":
                self.col = 0
                continue
            if ch == "\n":
                self.row = min(self.row + 1, self.rows - 1)
                continue
            if ch == "\b":
                self.col = max(0, self.col - 1)
                continue
            if ord(ch) < 32 or unicodedata.combining(ch):
                continue
            width = 2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1
            if self.col >= self.cols:
                self.col = 0
                self.row = min(self.row + 1, self.rows - 1)
            if 0 <= self.row < self.rows and 0 <= self.col < self.cols:
                self.grid[self.row][self.col] = ch
                self.bg_grid[self.row][self.col] = self.current_bg
                if width == 2 and self.col + 1 < self.cols:
                    self.grid[self.row][self.col + 1] = " "
                    self.bg_grid[self.row][self.col + 1] = self.current_bg
            self.col += width

    def _handle_csi(self, sequence, final):
        private = sequence.startswith("?")
        clean = sequence.lstrip("?><!")
        parts = [part for part in clean.split(";") if part]
        try:
            values = [int(part or "0") for part in parts]
        except ValueError:
            values = []
        first = values[0] if values else 0
        if final == "m" and not private:
            raw_parts = clean.split(";") if clean else [""]
            values = []
            for part in raw_parts:
                try:
                    values.append(int(part or "0"))
                except ValueError:
                    values.append(0)
            if not values:
                values = [0]
            index = 0
            while index < len(values):
                value = values[index]
                if value == 0 or value == 49:
                    self.current_bg = None
                elif value == 48 and index + 1 < len(values):
                    mode = values[index + 1]
                    if mode == 5 and index + 2 < len(values):
                        self.current_bg = ("indexed", values[index + 2])
                        index += 2
                    elif mode == 2 and index + 4 < len(values):
                        self.current_bg = (
                            "rgb",
                            values[index + 2],
                            values[index + 3],
                            values[index + 4],
                        )
                        index += 4
                    else:
                        index += 1
                index += 1
        if final in ("H", "f") and not private:
            row = (values[0] if values else 1) or 1
            col = (values[1] if len(values) > 1 else 1) or 1
            self.row = max(0, min(self.rows - 1, row - 1))
            self.col = max(0, min(self.cols - 1, col - 1))
        elif final == "A":
            self.row = max(0, self.row - max(first, 1))
        elif final == "B":
            self.row = min(self.rows - 1, self.row + max(first, 1))
        elif final == "C":
            self.col = min(self.cols - 1, self.col + max(first, 1))
        elif final == "D":
            self.col = max(0, self.col - max(first, 1))
        elif final == "E":
            self.row = min(self.rows - 1, self.row + max(first, 1))
            self.col = 0
        elif final == "F":
            self.row = max(0, self.row - max(first, 1))
            self.col = 0
        elif final == "G":
            self.col = max(0, min(self.cols - 1, max(first, 1) - 1))
        elif final == "d":
            self.row = max(0, min(self.rows - 1, max(first, 1) - 1))
        elif final == "J" and not private:
            if first in (2, 3):
                self._clear()
            elif first == 0:
                self._erase_to_end_of_line()
                for row in range(self.row + 1, self.rows):
                    self.grid[row] = [" "] * self.cols
            elif first == 1:
                self._erase_to_start_of_line()
                for row in range(0, self.row):
                    self.grid[row] = [" "] * self.cols
        elif final == "K" and not private:
            if first == 2:
                self.grid[self.row] = [" "] * self.cols
            elif first == 1:
                self._erase_to_start_of_line()
            else:
                self._erase_to_end_of_line()
        elif final == "X" and not private:
            count = max(first, 1)
            for col in range(self.col, min(self.cols, self.col + count)):
                self.grid[self.row][col] = " "
        elif final == "h" and private and first == 1049:
            self._clear()

    def _erase_to_end_of_line(self):
        for col in range(self.col, self.cols):
            self.grid[self.row][col] = " "
            self.bg_grid[self.row][col] = self.current_bg

    def _erase_to_start_of_line(self):
        for col in range(0, self.col + 1):
            self.grid[self.row][col] = " "
            self.bg_grid[self.row][col] = self.current_bg

    def _clear(self):
        self.grid = [[" "] * self.cols for _ in range(self.rows)]
        self.bg_grid = [[self.current_bg] * self.cols for _ in range(self.rows)]
        self.row = 0
        self.col = 0
