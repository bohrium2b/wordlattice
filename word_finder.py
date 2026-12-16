import os
import re
import urllib.request


def get_word_list():
    """Loads English words from the system dictionary or downloads a fallback list."""
    # Check standard macOS/Linux dictionary path first
    system_dict = "/usr/share/dict/words"
    if False and os.path.exists(system_dict):
        with open(system_dict, "r", encoding="utf-8") as f:
            return [line.strip().lower() for line in f if line.strip().isalpha()]

    # Fallback for Windows or systems without a built-in dictionary file
    local_dict = "words.txt"
    if not os.path.exists(local_dict):
        print("Downloading English word list (one-time setup)...")
        url = "https://raw.githubusercontent.com/dwyl/english-words/refs/heads/master/words.txt"
        urllib.request.urlretrieve(url, local_dict)

    with open(local_dict, "r", encoding="utf-8") as f:
        return [line.strip().lower() for line in f if line.strip().isalpha()]


def find_matching_words(pattern, word_list):
    """Finds all words matching the given pattern ('-' = any single letter)."""
    # Escape any accidental regex characters, then replace '-' with '[a-z]'
    regex_str = "^" + re.escape(pattern.lower()).replace(r"\-", "[a-z]") + "$"
    regex = re.compile(regex_str)

    # Deduplicate and sort the matches
    matches = sorted({word for word in word_list if regex.match(word)})
    return matches


if __name__ == "__main__":
    words = get_word_list()

    # Example using your pattern:
    user_patterns = ["ORVM-", "ORV-M", "OR-MV", "MRO-V", "MRVO-", "MRV-O", "VROM-", "VRO-M", "VR-MO", "-ROMV", "-RVOM", "-RVMO"]
    for user_pattern in user_patterns:
        results = find_matching_words(user_pattern, words)
        print("===============")
        print(f"Found {len(results)} matches for '{user_pattern}':")
        print(", ".join(results))

