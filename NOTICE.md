# MyKeySwitch: лицензии и заимствования

## Код MyKeySwitch

Код проекта распространяется по лицензии MIT (см. `LICENSE`). Сторонние
библиотеки (`windows-sys`, `winreg`, `serde`, `serde_json`, `dirs`, `image`,
`include_dir`, `anyhow`) используются на условиях их собственных лицензий
(MIT/Apache-2.0).

## Политика заимствований

- Код, тексты и данные из проектов с несовместимыми лицензиями (в том числе
  GPL-3.0-or-later) в MyKeySwitch не копируются. Идеи и поведение реализуются
  самостоятельно, по описанию требуемого результата.
- Сторонние ассеты и данные включаются только при наличии совместимой
  лицензии; их атрибуция хранится рядом с файлами.

## Ассеты

- **Флаги:** [flag-icons](https://github.com/lipis/flag-icons), лицензия MIT.
  Текст: `assets/flags/LICENSE.txt`. PNG-флаги и иконка приложения получены из
  SVG-исходников `flag-icons` скриптами в `tools/gen-flags` (в runtime не
  входят).
- **Частотные словари RU/EN:** [FrequencyWords](https://github.com/hermitdave/FrequencyWords)
  (Hermit Dave). Код репозитория — MIT (`assets/dict/FrequencyWords-LICENSE.txt`),
  частотные данные — CC BY-SA 4.0, источник — OpenSubtitles 2018 (OPUS).
  Подробности: `assets/dict/NOTICE.md`.
