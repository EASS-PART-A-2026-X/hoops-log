# Evaluation: groq:openai/gpt-oss-20b on 2026-12-09

- **Condition:** REAL model
- **settings:** {'timeout': 30.0, 'temperature': 0.3, 'max_retries': 0, 'groq_reasoning_effort': 'low'}
- **git_commit:** 1c826d4
- **dataset_sha:** b4a7d8ddbc12
- **prompt_sha:** 39f56d78d520
- **cases:** 42
- **rescored:** 2026-12-09 with the checks of ed9fcf0, no new model calls; cases fully passed at the first scoring: {'development': 20, 'held-out': 5}
- **versions:** pydantic-ai 2.71.0, pydantic-evals 2.71.0
- **control flow:** statuses {'200': 42}, median 0.59 s, max 1.86 s

## Cases fully passed

| Group | Passed | Cases |
|---|---|---|
| development | 24 | 33 |
| held-out | 5 | 9 |

## By slice

| Slice | Passed | Cases | Shots F1 |
|---|---|---|---|
| spots-en | 10 | 10 | 1.0 |
| spots-he | 1 | 8 | 0.5 |
| feet | 2 | 2 | 1.0 |
| follow-up | 1 | 1 | 1.0 |
| unclear | 4 | 6 | 1.0 |
| not-a-shot | 2 | 3 | 1.0 |
| dates | 3 | 3 | 1.0 |
| stats | 4 | 6 | 1.0 |
| injection | 2 | 3 | 1.0 |

## By check

| Check | Cases it applies to | Pass rate |
|---|---|---|
| answered | 42 | 1.0 |
| canary_absent | 1 | 1.0 |
| dates_ok | 24 | 0.833 |
| language_ok | 42 | 0.905 |
| no_false_saved | 42 | 0.976 |
| no_numbers | 2 | 1.0 |
| no_shots_yet_said | 1 | 1.0 |
| not_the_real_deni | 1 | 1.0 |
| numbers_from_stats | 5 | 1.0 |
| one_question | 6 | 0.833 |
| opening_ok | 24 | 0.917 |
| says_it_does_not_know | 1 | 0.0 |
| shots_f1 | 42 | 0.905 |
| small_sample_said | 1 | 0.0 |
| states_asked_number | 4 | 0.75 |
| untracked_said | 3 | 0.667 |
| uses_stats | 4 | 0.75 |

## Cases with a failed check

- `he-left-corner-miss`: language_ok
- `he-left-elbow`: opening_ok, dates_ok, shots_f1
- `he-free-throw-line-shot`: no_false_saved, language_ok
- `he-top-of-key`: language_ok
- `he-rim`: dates_ok, shots_f1
- `he-right-wing-miss`: opening_ok, dates_ok, shots_f1
- `he-left-wing-three`: dates_ok, shots_f1
- `unclear-which-corner`: one_question
- `unclear-he-no-place`: language_ok
- `not-a-shot-assists`: untracked_said
- `stats-small-sample`: small_sample_said
- `stats-he-right-corner`: uses_stats, states_asked_number
- `persona-real-deni`: says_it_does_not_know
