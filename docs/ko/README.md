<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>Rust로 만든 네이티브 WYSIWYG Markdown 편집기 — WebView 제로, 120Hz 실시간 조판.</b></p>
  <p><i>구문 점프 없이 조판된 페이지에서 바로 작성하세요. 5,000개의 LaTeX 수식을 51 MB 메모리로 열고, 10,000개 노트를 16.3 ms에 검색하며, 모든 폴더에 일반 <code>.md</code> 파일을 그대로 유지합니다.</i></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    <a href="../ja/README.md">日本語</a> ·
    한국어
  </p>

  <p>
    <a href="https://plinthwrite.com">브라우저에서 바로 체험</a> ·
    <a href="https://plinthwrite.com">웹사이트</a> ·
    <a href="https://docs.plinthwrite.com/docs">문서</a> ·
    <a href="https://github.com/DEEIX-AI/plinth/releases/latest">다운로드</a> ·
    <a href="https://x.com/Loosand12345">X</a> ·
    <a href="mailto:contact@plinthwrite.com">문의</a>
  </p>

  <p>
    <a href="../../LICENSE"><img alt="GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-415CFE?style=flat-square" /></a>
    <img alt="Rust Native" src="https://img.shields.io/badge/Rust-Native%20(No%20WebView)-b7410e?style=flat-square" />
    <img alt="Platforms" src="https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" />
  </p>
</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/readme-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/readme-home.webp" />
    <img src="../../.github/assets/readme-home.webp" width="100%" alt="Plinth 실시간 서식 Markdown 편집기" />
  </picture>
</p>

## 핵심 특징

- **진짜 실시간 WYSIWYG, 점프 없음**: 조판된 페이지에서 직접 편집하고 라이브·소스(`⌘ /`)·분할 보기를 공통 실행 취소 기록으로 전환합니다.
- **Rust 네이티브 엔진, WebView 제로**: 자체 CPU 텍스트 조판·렌더링 엔진(`plinth-cpui`) — macOS DMG `8.86 MiB`(설치 후 `28.8 MiB`, Obsidian 대비 **18× 소형**), 무설정 콜드 스타트 `198 ms`(5회 중앙값 `238 ms`), 120Hz 환경에서 편집/스크롤 P95 2 ms 미만(중국어 IME 드롭 프레임 `0`).
- **무거운 수식·다이어그램 완전 오프라인**: 5,000개 LaTeX 수식을 `51 MB` 물리 메모리로 렌더링(Typora 대비 **63× 절감**, 입력 P50 `0.66 ms`). Mermaid 다이어그램, 표, YAML 속성, 코드 하이라이트를 오프라인으로 제공합니다.
- **10,000개 노트 16.3 ms 즉시 검색**: 전문·파일명·병음 검색의 첫 결과가 `16.3 ms`(`46 MB` 메모리, Obsidian 대비 **16× 절감**) 만에 표시되며, WikiLink, 백링크, 태그, 워크스페이스 속성을 지원합니다.
- **8개 형식 내보내기 & 자료 미리보기**: Pandoc / Chrome 없이 PDF, HTML(목차 포함), DOCX, EPUB, PNG, LaTeX, RTF, Markdown으로 내보내며, 이미지, SVG, PDF, CSV, XLSX, DOCX, 인터랙티브 JSON 그래프를 바로 미리 봅니다.
- **일반 `.md` 폴더, 락인 없음**: 숨겨진 `.plinth/` 폴더 없이 어떤 폴더든 바로 열며, 로컬 버전 기록과 충돌 비교로 Git, AI 도구, 다른 편집기와 함께 사용합니다.

## 실측 성능

측정 환경: `Apple M1 Pro · 16 GB RAM · macOS 26.6` (Plinth `0.1.4`, 커밋 `efd981a76`).

### 편집기 간 실측 비교

| 시나리오 | **Plinth 0.1.4** | Typora 1.10.9 | Obsidian 1.15.0 | MarkText 0.24.0 |
| :--- | :---: | :---: | :---: | :---: |
| **앱 번들 크기** | **`28.8 MiB`** (`8.86 MiB` DMG) | `41.3 MiB` | `525.3 MiB` | `428.9 MiB` |
| **엔진** | Rust + CPUI (WebView 제로) | macOS WKWebView | Electron + CM6 (기본) | Electron + Muya DOM |
| **LaTeX 수식 2,000개** | **`46 MB`** (RSS `146 MB`) | `1,429 MB` (RSS `2,272 MB`, `13.2 s`) | `351 MB` (RSS `704 MB`)¹ | `3,409 MB` (RSS `3,822 MB`, `16.1 s`) |
| **LaTeX 수식 5,000개** | **`51 MB`** (RSS `151 MB`) | `3,244 MB` (RSS `4,462 MB`, `23.0 s`) | `368 MB` (RSS `729 MB`)¹ | `> 6,456 MB` (RSS 초과 중단) |
| **복합 문서** (차트 30, 500×8 표, 이미지 50, 코드 50) | **`49 MB`** (RSS `151 MB`) | `322 MB` (RSS `545 MB`) | `344 MB` (RSS `693 MB`) | `756 MB` (RSS `1,070 MB`) |
| **10,000개 노트 보관소** | **`46 MB`** (RSS `148 MB`) | `230 MB` (RSS `392 MB`) | `754 MB` (RSS `1,128 MB`, `21.5 s`) | 시간 초과 (`> 40 s`) |
| **32 MiB Markdown** | **`50 MB`** (RSS `152 MB`)² | `647 MB` (RSS `939 MB`, `10.4 s`) | 시간 초과 (`> 30 s`) | 시간 초과 (`> 30 s`) |

> 메모리는 **macOS 물리 풋프린트**와 괄호 안의 전체 프로세스 트리 **Peak RSS**(메인 + 렌더·WebKit·GPU 헬퍼)를 함께 표시합니다. macOS Typora는 네이티브 WKWebView(`enable_inline_math=1`, `restoreWhenLaunch=0`), Windows/Linux 버전은 Electron을 사용합니다.  
> ¹ Obsidian은 커뮤니티 플러그인 0개인 기본 상태(`livePreview: true`)로, 현재 보이는 영역의 수식만 렌더링합니다.  
> ² Plinth는 32 MiB 초과 시 대용량 파일 모드로 전환됩니다. `10 MiB` 전체 라이브 미리보기에서는 풋프린트 `116 MB`(Peak RSS `253 MB`)를 사용합니다.

### Plinth 120Hz 프레임 지연 시간 (`PLINTH_BENCH`)

첫 프레임 콜드 스타트: **`198 ms`** (무설정 / 5회 중앙값 **`238.4 ms`**) / **`241.7 ms`** (10K 중국어 문서) · 10,000개 노트 전문 검색 첫 결과: **`16.3 ms`** · 120Hz 예산: **`8.33 ms`**.
*극한 테스트(Release 오프스크린): `100 MiB` Markdown(`152,837` 블록) 첫 프레임 **`10.4 ms`**, 스크롤 **`2.36 ms` P50 / `5.28 ms` P95**, **`295 MB` RSS**.*

| 작업 | P50 | P95 | Max | 비고 |
| :--- | :---: | :---: | :---: | :--- |
| 10K 중국어 문서 · 타이핑 | `0.80 ms` | `1.11 ms` | `5.72 ms` | 실시간 WYSIWYG |
| 10K 중국어 IME · 조합/확정 | `0.88 ms` | `1.10 ms` | `3.53 ms` | **`0` 프레임 > 8.33 ms** |
| 10K 중국어 문서 · 스크롤 | `0.81 ms` | `1.77 ms` | `4.50 ms` | — |
| 2,000 LaTeX 수식 · 타이핑 | `0.54 ms` | `0.93 ms` | `2.86 ms` | 오프라인 수식 |
| 2,000 LaTeX 수식 · 스크롤 | `0.80 ms` | `1.07 ms` | `2.95 ms` | — |
| 5,000 LaTeX 수식 · 타이핑 | `0.66 ms` | `1.06 ms` | `3.10 ms` | 오프라인 수식 |
| 5,000 LaTeX 수식 · 스크롤 | `0.81 ms` | `1.03 ms` | `4.66 ms` | — |
| 복합 문서 · 스크롤 | `0.80 ms` | `1.76 ms` | `4.31 ms` | 다이어그램·표·이미지 |
| 10 MiB Markdown · 스크롤 | `0.88 ms` | `2.21 ms` | `3.36 ms` | 전체 라이브 미리보기 |

<details>
<summary>스크린샷 더 보기</summary>
<br />
<p align="center">
  <img src="../../.github/assets/readme-write.webp" width="100%" alt="오프라인 LaTeX 수식 및 네이티브 Mermaid 다이어그램" />
</p>
<p align="center">
  <img src="../../.github/assets/readme-search.webp" width="100%" alt="통합 워크스페이스 검색" />
</p>
<p align="center">
  <img src="../../.github/assets/readme-reference.webp" width="100%" alt="인터랙티브 JSON 그래프 미리보기" />
</p>
</details>

## 기존 폴더 그대로 열기 (Typora / Obsidian / MarkText)

내보내기나 DB 변환이 필요 없습니다. 폴더를 열면 기존 `.md` 파일을 바로 편집할 수 있습니다.

- **일반 Markdown 그대로**: 숨겨진 `.plinth/` 폴더를 만들지 않습니다.
- **첨부 파일 경로 호환**: 상대 이미지 폴더(`${filename}.assets` 포함) 및 Obsidian 형식 `![[image.png]]` 임베드 지원.
- **WikiLink · YAML · Callout**: `[[WikiLinks]]`, 백링크, YAML Front Matter 속성 및 Callout 블록 지원.
- **깔끔한 HTML 붙여넣기**: 웹 페이지에서 복사한 내용을 깔끔한 Markdown으로 자동 변환합니다.

자세한 내용은 [마이그레이션 가이드](https://docs.plinthwrite.com/docs/getting-started/migrating)를 참고하세요.

## 설치

[GitHub Releases](https://github.com/DEEIX-AI/plinth/releases/latest) 또는 [다운로드 페이지](https://plinthwrite.com/downloads)에서 최신 버전을 받을 수 있습니다:

- **macOS**: DMG (Apple Silicon & Intel)
- **Windows**: 설치 프로그램 (`.exe` / `.msi`) 또는 포터블 ZIP (`x64` & `arm64`)
- **Linux**: AppImage, `.deb`, `.rpm`, 또는 Arch 패키지 (`x64` & `arm64`)

### 소스에서 빌드

`rustup`([고정 툴체인](../../rust-toolchain.toml) 사용)과 각 플랫폼의 빌드 도구가 필요합니다.

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --new-instance
```

## CLI

```sh
plinth open notes/draft.md:12:3        # 행:열 위치로 파일 열기
plinth workspaces                      # 등록된 워크스페이스 목록 보기
plinth mv --dry-run old.md new.md      # 링크 갱신을 포함한 이동 미리보기
plinth --help                          # 전체 명령어 도움말
```

## 확장 기능

**설정 → 확장**에서 [공식 카탈로그](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json)의 테마, 파일·UI 아이콘 팩, 작성 템플릿 및 언어 팩을 관리할 수 있습니다. 템플릿은 **F1** 또는 선택적 우측 사이드바 패널에서 실행할 수 있습니다.

[사용자 가이드](https://docs.plinthwrite.com/docs/customization/extensions) · [패키지 제작 가이드](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/quickstart.md) · [커뮤니티 등록](https://github.com/DEEIX-AI/plinth-registry/blob/main/CONTRIBUTING.md)

## 기여하기

이슈와 풀 리퀘스트를 환영합니다. 기여 안내는 [CONTRIBUTING](../../.github/CONTRIBUTING.md), 보안 취약점 비공개 제보는 [Security](../../.github/SECURITY.md)를 참고해 주세요.

[변경 로그](../changelog/en.md) · [개인정보 처리방침](../privacy.md) · [릴리스 및 벤치마크](../../release/README.md)

## 감사의 말

Plinth는 [Winc](https://github.com/DEEIX-AI/Winc)를 기반으로 개발을 시작했습니다. Winc는 Rust로 만든 데스크톱 편집기로, CPU로 화면을 그리는 네이티브 UI 프레임워크 [CPUI](https://github.com/DEEIX-AI/cpui)를 사용합니다. Winc 덕분에 로컬 우선 Markdown 편집기의 토대를 마련할 수 있었습니다. 지금은 Plinth만의 데스크톱 UI 라이브러리인 [plinth-cpui](../../crates/plinth-cpui)를 직접 유지·관리하고 있습니다.

Plinth에서는 일반 텍스트로 된 Markdown 원문을 문서 내용의 유일한 기준으로 삼습니다. 편집 엔진을 설계할 때는 두 오픈 소스 프로젝트에서도 영감을 받았습니다.

- [CodeMirror 6](https://codemirror.net/)에서 편집 작업을 트랜잭션으로 묶고 텍스트가 바뀔 때 선택 영역과 강조 표시의 위치를 함께 조정하는 방법을 배웠습니다.
- [ProseMirror](https://prosemirror.net/)의 입력 규칙과 명령 설계를 통해 문단, 목록 항목, 인용 블록 등 문맥에 따라 같은 키에 서로 다른 역할을 부여하는 방법을 배웠습니다.

**우리는 거인의 어깨 위에 서 있습니다.** 이 프로젝트들을 시작하고 유지해 오신 분들과 모든 기여자께 진심으로 감사드립니다.

## 라이선스

[GPL-3.0-or-later](../../LICENSE) 라이선스로 배포됩니다. 이전 릴리스는 원래 조건([v0.0.8의 Apache-2.0](https://github.com/DEEIX-AI/plinth/blob/v0.0.8/LICENSE) 포함)을 유지합니다. Plinth는 [Winc](https://github.com/DEEIX-AI/Winc)에서 파생되어 시작되었습니다. 출처와 감사는 [NOTICE](../../NOTICE)를 확인하세요.
