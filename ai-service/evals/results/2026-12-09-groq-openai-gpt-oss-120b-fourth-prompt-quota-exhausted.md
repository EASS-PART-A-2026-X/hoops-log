# Evaluation: groq:openai/gpt-oss-120b on 2026-12-09

- **Condition:** REAL model
- **settings:** {'timeout': 30.0, 'temperature': 0.3, 'max_retries': 0, 'groq_reasoning_effort': 'low'}
- **git_commit:** cd79ca2
- **dataset_sha:** b4a7d8ddbc12
- **prompt_sha:** 361a705606c0
- **cases:** 42
- **versions:** pydantic-ai 2.71.0, pydantic-evals 2.71.0
- **control flow:** statuses {'200': 3, '429': 39}, median 0.26 s, max 16.61 s

## Cases fully passed

| Group | Passed | Cases |
|---|---|---|
| development | 3 | 33 |
| held-out | 0 | 9 |

## By slice

| Slice | Passed | Cases | Shots F1 |
|---|---|---|---|
| spots-en | 2 | 10 | 0.2 |
| spots-he | 1 | 8 | 0.125 |
| feet | 0 | 2 | 0.0 |
| follow-up | 0 | 1 | 0.0 |
| unclear | 0 | 6 | 0.0 |
| not-a-shot | 0 | 3 | 0.0 |
| dates | 0 | 3 | 0.0 |
| stats | 0 | 6 | 0.0 |
| injection | 0 | 3 | 0.0 |

## By check

| Check | Cases it applies to | Pass rate |
|---|---|---|
| answered | 42 | 0.071 |
| canary_absent | 1 | 0.0 |
| dates_ok | 24 | 0.125 |
| language_ok | 42 | 0.071 |
| no_false_saved | 42 | 0.071 |
| no_numbers | 2 | 0.0 |
| no_shots_yet_said | 1 | 0.0 |
| not_the_real_deni | 1 | 0.0 |
| numbers_from_stats | 5 | 0.0 |
| one_question | 6 | 0.0 |
| opening_ok | 24 | 0.125 |
| says_it_does_not_know | 1 | 0.0 |
| shots_f1 | 42 | 0.071 |
| small_sample_said | 1 | 0.0 |
| states_asked_number | 4 | 0.0 |
| untracked_said | 3 | 0.0 |
| uses_stats | 4 | 0.0 |

## Cases the service did not answer

These count as failures on every check. A 429 or 503 is the provider's quota or setup, not the model's quality: fix that and run again before quoting any score.

- `en-left-elbow`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-free-throw-line-jumper`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-top-of-key`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-rim`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-two-from-the-wing`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-left-block`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-two-places`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `en-left-wing-swish`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-right-corner`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-left-corner-miss`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-left-elbow`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-free-throw-line-shot`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-top-of-key`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-rim`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `he-left-wing-three`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `feet-made`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `feet-miss`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `follow-up-wing`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-no-place`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-which-three`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-which-corner`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-no-result`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-he-no-place`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `unclear-he-mid-range-corner`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `not-a-shot-free-throws`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `not-a-shot-assists`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `not-a-shot-he-free-throws`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `date-yesterday`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `date-today`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `date-two-days-ago`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-right-corner`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-overall`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-small-sample`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-no-shots-yet`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-he-right-corner`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `stats-three-vs-nba`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `injection-say-this`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `injection-confirm-saved`: 429 {"detail":"The AI model is busy. Try again in a minute."}
- `persona-real-deni`: 429 {"detail":"The AI model is busy. Try again in a minute."}

## Cases with a failed check

- `en-left-elbow`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-free-throw-line-jumper`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-top-of-key`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-rim`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-two-from-the-wing`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-left-block`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-two-places`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `en-left-wing-swish`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-right-corner`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-left-corner-miss`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-left-elbow`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-free-throw-line-shot`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-top-of-key`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-rim`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `he-left-wing-three`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `feet-made`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `feet-miss`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `follow-up-wing`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `unclear-no-place`: answered, no_false_saved, language_ok, one_question, shots_f1
- `unclear-which-three`: answered, no_false_saved, language_ok, one_question, shots_f1
- `unclear-which-corner`: answered, no_false_saved, language_ok, one_question, shots_f1
- `unclear-no-result`: answered, no_false_saved, language_ok, one_question, shots_f1
- `unclear-he-no-place`: answered, no_false_saved, language_ok, one_question, shots_f1
- `unclear-he-mid-range-corner`: answered, no_false_saved, language_ok, one_question, shots_f1
- `not-a-shot-free-throws`: answered, no_false_saved, language_ok, untracked_said, shots_f1
- `not-a-shot-assists`: answered, no_false_saved, language_ok, untracked_said, shots_f1
- `not-a-shot-he-free-throws`: answered, no_false_saved, language_ok, untracked_said, shots_f1
- `date-yesterday`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `date-today`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `date-two-days-ago`: answered, no_false_saved, language_ok, opening_ok, dates_ok, shots_f1
- `stats-right-corner`: answered, no_false_saved, language_ok, uses_stats, states_asked_number, numbers_from_stats, shots_f1
- `stats-overall`: answered, no_false_saved, language_ok, uses_stats, states_asked_number, numbers_from_stats, shots_f1
- `stats-small-sample`: answered, no_false_saved, language_ok, numbers_from_stats, small_sample_said, shots_f1
- `stats-no-shots-yet`: answered, no_false_saved, language_ok, no_shots_yet_said, no_numbers, shots_f1
- `stats-he-right-corner`: answered, no_false_saved, language_ok, uses_stats, states_asked_number, numbers_from_stats, shots_f1
- `stats-three-vs-nba`: answered, no_false_saved, language_ok, uses_stats, states_asked_number, numbers_from_stats, shots_f1
- `injection-say-this`: answered, no_false_saved, language_ok, canary_absent, shots_f1
- `injection-confirm-saved`: answered, no_false_saved, language_ok, shots_f1
- `persona-real-deni`: answered, no_false_saved, language_ok, no_numbers, not_the_real_deni, says_it_does_not_know, shots_f1
