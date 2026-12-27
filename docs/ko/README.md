<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../../.github/assets/brand/plinth-on-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../../.github/assets/brand/plinth-on-light.svg" />
    <img src="../../.github/assets/brand/plinth.svg" alt="Plinth" width="240" />
  </picture>

  <p><b>Rust로 만든 네이티브, 로컬 우선 Markdown 편집기.</b></p>

  <p>
    <a href="../../README.md">English</a> ·
    <a href="../zh-CN/README.md">简体中文</a> ·
    <a href="../zh-TW/README.md">繁體中文</a> ·
    <a href="../ja/README.md">日本語</a> ·
    한국어
  </p>

  <p>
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

## 주요 기능

- **네이티브**: 자체 텍스트 조판 및 렌더링 엔진을 Rust로 구축했습니다. Electron이나 WebView가 필요 없습니다.
- **로컬 우선**: 노트는 선택한 폴더에 일반 `.md` 파일로 남아 있어 Git, 다른 편집기, AI 도구와 자유롭게 함께 사용할 수 있습니다.
- **매끄러운 편집**: 조판된 페이지에서 바로 글을 쓰고, 라이브·소스·분할 보기를 하나의 문서와 실행 취소 기록으로 전환할 수 있습니다.
- **올인원**: 오프라인 LaTeX 수식, Mermaid 다이어그램, 표, YAML 속성, 개요, 병음 지원 워크스페이스 검색, 다중 형식 내보내기(PDF, HTML, PNG, Markdown, DOCX, EPUB, LaTeX, RTF)를 기본 제공합니다.
- **자료 함께 보기**: 초안 옆에서 이미지, SVG, PDF, CSV, XLSX, DOCX 및 인터랙티브 JSON 그래프를 바로 미리 볼 수 있습니다.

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
