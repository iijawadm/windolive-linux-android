from windolive.providers.base import ProviderError
from windolive.providers.gemini import FALLBACK_MODEL, retired_model_replacement


def test_retired_model_names_its_successor():
    e = ProviderError(
        "HTTP 404 from generativelanguage.googleapis.com: This model models/gemini-4-argon is no longer "
        "available to new users. Please update your code to use models/gemini-4-carbon for the latest features."
    )
    assert retired_model_replacement(e) == "gemini-4-carbon"


def test_retired_without_a_name_falls_back_and_other_errors_do_not():
    e = ProviderError("HTTP 404 from generativelanguage.googleapis.com: model is no longer available")
    assert retired_model_replacement(e) == FALLBACK_MODEL
    assert retired_model_replacement(ProviderError("HTTP 404 from x: not found")) is None
    assert retired_model_replacement(ProviderError("HTTP 429 from x: no longer available")) is None
