"""How a query is compared with a text."""
import unicodedata


def normalize(text: str, nfkc: bool = False) -> str:
    """NFC, or NFKC to treat full and half width alike; outer spaces removed."""
    return unicodedata.normalize("NFKC" if nfkc else "NFC", text).strip()


def matches(query: str, text: str, match: str = "exact", nfkc: bool = False) -> bool:
    query, text = normalize(query, nfkc), normalize(text, nfkc)
    if not query:
        return False
    if match == "exact":
        return query == text
    if match == "contains":
        return query in text
    raise ValueError("match is 'exact' or 'contains'")
