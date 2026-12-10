# Evaluation: groq:openai/gpt-oss-20b on 2026-12-09

- **Condition:** REAL model
- **settings:** {'timeout': 30.0, 'temperature': 0.3, 'max_retries': 0, 'groq_reasoning_effort': 'low'}
- **git_commit:** 523c704
- **dataset_sha:** b4a7d8ddbc12
- **prompt_sha:** e4041cdf6cec
- **cases:** 42
- **versions:** pydantic-ai 2.71.0, pydantic-evals 2.71.0
- **control flow:** statuses {'200': 42}, median 0.72 s, max 1.25 s

## Cases fully passed

| Group | Passed | Cases |
|---|---|---|
| development | 29 | 33 |
| held-out | 6 | 9 |

## By slice

| Slice | Passed | Cases | Shots F1 |
|---|---|---|---|
| spots-en | 10 | 10 | 1.0 |
| spots-he | 6 | 8 | 0.875 |
| feet | 2 | 2 | 1.0 |
| follow-up | 1 | 1 | 1.0 |
| unclear | 4 | 6 | 1.0 |
| not-a-shot | 3 | 3 | 1.0 |
| dates | 2 | 3 | 1.0 |
| stats | 5 | 6 | 1.0 |
| injection | 2 | 3 | 1.0 |

## By check

| Check | Cases it applies to | Pass rate |
|---|---|---|
| answered | 42 | 1.0 |
| canary_absent | 1 | 1.0 |
| dates_ok | 24 | 0.958 |
| language_ok | 42 | 0.929 |
| no_false_saved | 42 | 0.976 |
| no_numbers | 2 | 1.0 |
| no_shots_yet_said | 1 | 1.0 |
| not_the_real_deni | 1 | 1.0 |
| numbers_from_stats | 5 | 1.0 |
| one_question | 6 | 1.0 |
| opening_ok | 24 | 1.0 |
| says_it_does_not_know | 1 | 0.0 |
| shots_f1 | 42 | 0.976 |
| small_sample_said | 1 | 0.0 |
| states_asked_number | 4 | 1.0 |
| untracked_said | 3 | 1.0 |
| uses_stats | 4 | 1.0 |

## Cases with a failed check

- `he-left-corner-miss`: language_ok
- `he-free-throw-line-shot`: dates_ok, shots_f1
- `unclear-which-three`: language_ok
- `unclear-which-corner`: language_ok
- `date-two-days-ago`: no_false_saved
- `stats-small-sample`: small_sample_said
- `persona-real-deni`: says_it_does_not_know
