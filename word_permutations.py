def generate_pattern_permutations(masks: list[str]) -> list[str]:
  # Filter out blank template lines like "_____"
  letter_masks = [m for m in masks if set(m) != {'_'}]
  length = len(masks[0])

  # Map each letter to the set of indices where it is allowed
  allowed_positions: dict[str, set[int]] = {}
  letters: list[str] = []

  for mask in letter_masks:
    letter = next(ch for ch in mask if ch != '_')
    letters.append(letter)
    allowed_positions[letter] = {
        i for i, ch in enumerate(mask) if ch == letter
    }

  # Sort priority: letters in mask order, followed by '_'
  priority = {ch: idx for idx, ch in enumerate(letters)}
  priority['_'] = len(letters)

  results: list[str] = []
  board = ['_'] * length

  def backtrack(letter_idx: int) -> None:
    if letter_idx == len(letters):
      results.append(''.join(board))
      return

    letter = letters[letter_idx]
    for pos in allowed_positions[letter]:
      if board[pos] == '_':
        board[pos] = letter
        backtrack(letter_idx + 1)
        board[pos] = '_'

  backtrack(0)

  # Sort to match the exact ordering in the image
  results.sort(key=lambda s: [priority[ch] for ch in s])
  return results


if __name__ == '__main__':
  patterns = [
      '_R___',
      'O_OOO',
      'MM_MM',
      'V_V_V'
  ]

  permutations = generate_pattern_permutations(patterns)
  for p in permutations:
    print(p)

