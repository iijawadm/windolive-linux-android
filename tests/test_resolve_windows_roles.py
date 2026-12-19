"""Windows element names, pages and Arabic targets in the Live resolver."""

from windolive.live.resolve import match_ax, words

PROFILE = {"role": "button", "title": "Mustafa Bushra", "x": 1500, "y": 10, "w": 30, "h": 30}
SEARCH = {"role": "field", "title": "Search", "page": "Instagram", "x": 100, "y": 200, "w": 300, "h": 30}
RESULT = {"role": "link", "title": "Mustafa Bushra", "page": "Instagram", "x": 100, "y": 260, "w": 300, "h": 40}


def test_arabic_words():
    assert words("زر الإرسال") == ["زر", "الإرسال"]
    assert words("Search box") == ["search", "box"]


def test_the_page_search_field_not_the_browser_profile_button():
    c, _ = match_ax("Instagram search box", [PROFILE, SEARCH])
    assert c is SEARCH
    c, _ = match_ax("search field", [PROFILE, SEARCH])
    assert c is SEARCH


def test_same_name_in_page_beats_toolbar():
    c, _ = match_ax("Mustafa Bushra", [PROFILE, RESULT])
    assert c is RESULT


def test_windows_role_words():
    ok = {"role": "button", "title": "Send", "x": 0, "y": 0, "w": 10, "h": 10}
    text = {"role": "text", "title": "Send", "x": 0, "y": 50, "w": 10, "h": 10}
    c, _ = match_ax("Send button", [text, ok])
    assert c is ok
    c, _ = match_ax("زر Send", [text, ok])
    assert c is ok
