<p align="right"><a href="README.md">English</a> · <b>한국어</b></p>

<p align="center"><img src="site/media/icon-512.png" width="112" height="112" alt=""></p>

<h1 align="center">Tsuta Trellis</h1>

<p align="center">
  유리처럼 비치는 Windows 11용 파일 탐색기입니다.<br>
  폴더는 옆 컬럼으로 이어서 열리고, 지나온 길은 초록 가지로 남고,<br>
  문서는 목록 바로 옆에 펼쳐집니다.
</p>

<p align="center">
  <a href="https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Setup.exe"><img src="assets/download-ko.webp" height="52" alt="Windows용 내려받기"></a>
  &nbsp;
  <a href="https://phytoritas.github.io/tsuta-trellis/ko/"><img src="assets/homepage-ko.webp" height="52" alt="홈페이지 보기"></a>
</p>

<p align="center">
  <a href="https://github.com/Phytoritas/tsuta-trellis/releases/latest"><img src="https://img.shields.io/github/v/release/Phytoritas/tsuta-trellis?label=release&color=106854" alt="최신 릴리스"></a>
  <a href="https://github.com/Phytoritas/tsuta-trellis/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Phytoritas/tsuta-trellis/ci.yml?branch=main&label=tests" alt="테스트 상태"></a>
  <img src="https://img.shields.io/badge/Windows%2011-x64-106854" alt="Windows 11 64비트">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-106854" alt="MIT 라이선스"></a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark-ko.webp">
  <img src="assets/hero-light-ko.webp" alt="토마토 정원에 걸린 Tsuta Trellis 창. 폴더 네 개가 나란히 열려 초록 가지로 이어지고, 오른쪽에 익어 가는 토마토 화방 사진이 보입니다.">
</picture>

## 움직이는 모습

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="assets/columns-dark-ko.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/columns-light-ko.webp">
  <source media="(prefers-color-scheme: dark)" srcset="assets/tour-dark-ko.webp">
  <img src="assets/tour-light-ko.webp" alt="20초 둘러보기. 폴더를 따라 사진까지 가고, PDF를 한 쪽씩 읽고, 다운로드 폴더를 종류별로 묶고, 폴더를 채운 것을 지도로 봅니다.">
</picture>

## 할 수 있는 일

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/read-dark-ko.webp">
        <img src="assets/read-light-ko.webp" alt="PDF를 고르자 첫 쪽이 목록 옆에 나타난 모습.">
      </picture>
      <h3>열기 전에 먼저 읽기</h3>
      PDF, Word, PowerPoint, Excel, 한글 문서가 목록 옆에 쪽 그대로 나타납니다. <kbd>Space</kbd>를 누르면 크게 보고 방향키로 넘깁니다. Office나 한컴오피스가 없어도 됩니다.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/room-dark-ko.webp">
        <img src="assets/room-light-ko.webp" alt="폴더 안의 항목이 크기에 따라 넓고 좁은 초록 칸으로 나뉜 지도.">
      </picture>
      <h3>무엇이 자리를 차지하는지 한눈에</h3>
      폴더에서 <kbd>Space</kbd>를 누르면 내용이 지도로 바뀝니다. 칸이 클수록 자리를 많이 차지합니다. 칸을 누르면 그 안으로 들어갑니다.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/groups-dark-ko.webp">
        <img src="assets/groups-light-ko.webp" alt="다운로드 폴더의 파일이 종류별로 묶이고 묶음마다 개수와 크기가 보이는 모습.">
      </picture>
      <h3>다운로드 폴더를 단축키 하나로 정리해서 보기</h3>
      <kbd>Ctrl</kbd>+<kbd>G</kbd>를 누르면 파일이 종류별로 모이고, 묶음마다 개수와 크기가 보입니다. 날짜별로도 묶을 수 있습니다. 파일의 실제 위치는 그대로입니다.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark-ko.webp">
        <img src="assets/search-light-ko.webp" alt="화방이라는 말이 든 문서들과 그 문장, 쪽과 슬라이드와 행 번호.">
      </picture>
      <h3>문장으로 파일 찾기</h3>
      <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>는 문서와 표와 텍스트의 안쪽까지 찾아서 몇 쪽, 몇 번째 슬라이드, 몇 행인지 알려 줍니다. 결과를 고르면 미리보기가 그 자리에서 열립니다.
    </td>
  </tr>
</table>

- **지나온 길이 눈앞에.** 고른 폴더들이 가지로 이어져 있어서 어느 단계로든 한 번에 돌아갑니다.
- **되돌리기.** <kbd>Ctrl</kbd>+<kbd>Z</kbd>로 복사, 이동, 이름 바꾸기, 휴지통으로 보낸 일을 되돌립니다.
- **내 순서대로 즐겨찾기.** 위아래로 끌어 순서를 바꿉니다. 맨 위에 둔 폴더가 처음에 열립니다.
- **단축키 하나로.** 닫은 창은 트레이에서 기다리고, 어디서든 <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd>로 다시 나타납니다.
- **탭과 두 칸.** 폴더를 탭으로 열거나, 창을 나눠 이쪽에서 저쪽으로 복사합니다.
- **따라다니는 태그.** Trellis에서 옮기거나 이름을 바꾸면 태그도 따라갑니다. 파일에는 아무것도 쓰지 않습니다.
- **원하는 만큼 투명하게.** 밝은 화면과 어두운 화면에서 유리의 투명도를 조절합니다.
- **망가진 문서 앞에서도 차분하게.** 문서는 별도 프로세스에서 읽으므로 하나가 잘못돼도 창은 계속 움직입니다.
- **한국어와 영어.** Windows의 언어를 따르고, 설정에서 바꿀 수 있습니다.

## Windows 탐색기와 나란히 재 본 속도

폴더를 연 순간부터 이름이 화면에 보일 때까지 걸린 시간입니다. 짧을수록 좋습니다.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/speed-dark-ko.webp">
  <img src="assets/speed-light-ko.webp" alt="Windows 폴더 다섯 개를 여는 시간. 항목이 25,942개인 WinSxS는 Tsuta Trellis 68 ms와 탐색기 162 ms, System32는 15와 135 ms, INF는 12와 25 ms, drivers는 16과 29 ms, Cursors는 10과 33 ms입니다.">
</picture>

AMD Ryzen 9 7950X3D, 메모리 64 GB, NVMe SSD, Windows 11 26H2인 PC에서 번갈아 열다섯 번씩 잰 가운데 값입니다. 한 번 읽은 적이 있는 폴더이고, 다른 프로그램 몇 개가 함께 돌고 있었습니다. 탐색기는 파일 목록만, Trellis는 클릭부터 이름을 그릴 때까지의 시간입니다. 드라이브와 폴더에 따라 달라지며, [측정 도구](crates/app/examples)로 내 폴더도 직접 재 볼 수 있습니다.

실행하면 0.1초 만에 창이 보입니다. 트레이에서 기다릴 때는 메모리를 약 60 MB 쓰고 프로세서는 쓰지 않습니다.

## 내려받기

| 파일 | 내용 |
| --- | --- |
| [Tsuta-Trellis-Setup.exe](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Setup.exe) | 내 계정에 설치하고 시작 메뉴와 제거 프로그램을 함께 넣습니다. 관리자 권한은 필요 없습니다. |
| [Tsuta-Trellis-Portable.zip](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/Tsuta-Trellis-Portable.zip) | 아무 곳에나 풀어서 실행합니다. 설정은 사용자 폴더에 저장됩니다. |
| [SHA256SUMS.txt](https://github.com/Phytoritas/tsuta-trellis/releases/latest/download/SHA256SUMS.txt) | 두 파일의 체크섬입니다. |

Windows 11 64비트(x64)에서 돌아갑니다. Windows 10과 ARM에서는 시험하지 않았습니다.

> [!NOTE]
> 아직 코드 서명이 없어서 처음 실행할 때 Windows가 경고를 보일 수 있습니다. **추가 정보**를 누른 뒤 **실행**을 고르면 됩니다.
> 모든 릴리스는 GitHub Actions가 이 저장소의 소스로 빌드합니다. 받은 파일이 거기서 나왔는지는 [GitHub CLI](https://cli.github.com)로 확인할 수 있습니다.
>
> ```powershell
> gh attestation verify .\Tsuta-Trellis-Setup.exe --repo Phytoritas/tsuta-trellis
> ```

새 버전으로 바꾸려면 새 설치 파일을 실행하면 됩니다. 켜져 있는 Trellis를 끝내고 프로그램을 바꾼 다음 열려 있던 탭을 다시 열고, 설정은 그대로 둡니다. Trellis가 스스로 새 버전을 확인하지는 않으므로, 소식을 받으려면 이 저장소의 릴리스를 Watch로 지켜봐 주세요.

## 처음 쓰기

- 폴더를 누르면 옆 컬럼에서 열리고, 파일을 누르면 오른쪽에 미리보기가 나타납니다.
- 창을 닫으면 트레이로 숨습니다. Windows 11은 새 트레이 아이콘을 ^ 안쪽에 넣어 두므로, 늘 보이게 하려면 한 번 끌어내 두세요. 완전히 끝내려면 <kbd>Ctrl</kbd>+<kbd>Q</kbd>를 누릅니다.
- 빈 곳을 우클릭하면 묶기, 정렬, 새 폴더가 나옵니다. <kbd>Shift</kbd>+<kbd>F10</kbd>은 다른 프로그램의 항목이 들어 있는 Windows 메뉴를 엽니다.
- OneCommander를 쓰고 있었다면 처음 켤 때 그 즐겨찾기를 읽어 옵니다. OneCommander의 설정은 그대로 둡니다.

## 키보드

| 키 | 하는 일 |
| --- | --- |
| 방향키 | 컬럼 사이와 목록 안에서 움직이기 |
| 글자 입력 | 그 글자로 시작하는 이름으로 가기, 한글은 입력 중인 글자도 맞춤 |
| <kbd>Enter</kbd> | 열기 |
| <kbd>Space</kbd> | 파일은 크게 보기, 폴더는 공간 지도 |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | 지금 폴더 아래에서 이름으로 찾기 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | 파일 내용에서 찾기 |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | 확장자별로 묶어 보기 |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> | 경로 입력 |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | 마지막 작업 되돌리기, 진행 중이면 멈추고 되돌리기 |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> | 다른 프로그램을 쓰는 중에도 창을 불러내고 숨기기 |

<details>
<summary><b>모든 단축키</b></summary>

| 키 | 하는 일 |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>C</kbd>, <kbd>Ctrl</kbd>+<kbd>X</kbd>, <kbd>Ctrl</kbd>+<kbd>V</kbd> | 복사, 잘라내기, 붙여넣기 |
| <kbd>F2</kbd> | 이름 바꾸기 |
| <kbd>Delete</kbd>, <kbd>Ctrl</kbd>+<kbd>D</kbd> | 휴지통으로 보내기 |
| <kbd>Shift</kbd>+<kbd>Delete</kbd> | 물어본 뒤 완전히 지우기 |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | 모두 고르기 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | 새 폴더 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | 경로 복사 |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> | 속성 |
| <kbd>Shift</kbd>+<kbd>F10</kbd> | Windows 메뉴 |
| <kbd>Ctrl</kbd>+<kbd>T</kbd>, <kbd>Ctrl</kbd>+<kbd>W</kbd>, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | 탭 열기, 닫기, 다음 탭 |
| <kbd>Ctrl</kbd>+<kbd>1</kbd>, <kbd>Ctrl</kbd>+<kbd>2</kbd> | 한 칸, 위아래로 나눈 두 칸 |
| <kbd>Tab</kbd> | 다른 칸으로 |
| <kbd>Alt</kbd>+<kbd>←</kbd>, <kbd>Alt</kbd>+<kbd>→</kbd>, <kbd>Alt</kbd>+<kbd>↑</kbd> | 뒤로, 앞으로, 상위 폴더 |
| <kbd>Ctrl</kbd>+<kbd>P</kbd>, <kbd>Ctrl</kbd>+<kbd>H</kbd> | 미리보기 패널, 숨김 항목 |
| <kbd>F5</kbd>, <kbd>Ctrl</kbd>+<kbd>R</kbd> | 새로 고침 |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | 설정 |
| <kbd>Ctrl</kbd>+<kbd>Q</kbd> | 트레이 아이콘까지 완전히 끝내기 |

크게 보기에서는 <kbd>Page Up</kbd>과 <kbd>Page Down</kbd>으로 읽어 내려가고, <kbd>←</kbd>와 <kbd>→</kbd>로 쪽이나 시트를 넘기고, <kbd>↑</kbd>와 <kbd>↓</kbd>로 다음 파일로 갑니다. 마우스 휠은 사진을 한 장씩 넘기고, 문서는 끝까지 읽은 뒤에 다음 파일로 갑니다. 파일 이름 위에서 굴리면 바로 다음 파일로 갑니다. <kbd>Ctrl</kbd>과 마우스 휠로 확대하고 <kbd>Ctrl</kbd>+<kbd>0</kbd>으로 되돌립니다.

</details>

## 미리보기

| 파일 | 보이는 모습 |
| --- | --- |
| PDF, XPS, HWP, HWPX, DOCX, PPTX, ODT, ODP, RTF | 쪽이나 슬라이드 |
| XLSX, XLSB, XLS, ODS, CELL, CSV, TSV | 표, 시트마다 이름표 |
| Markdown, HTML, Jupyter notebook, EPUB | 창 너비에 맞춘 글 |
| 그림, SVG, 동영상 | 그림과 첫 장면 |
| ZIP, 7z, RAR, TAR, GZ | 안에 든 목록 |
| TTF, OTF | 글꼴 견본 |
| 코드와 텍스트 | 줄 번호와 함께 |
| DOC, PPT | 배치 없이 글자만 |

## 다른 프로그램에서 부르기

| 명령 | 하는 일 |
| --- | --- |
| `tsuta-trellis [--line N] 경로` | 폴더는 탭으로 엽니다. 파일은 들어 있는 폴더에서 골라 주고, 미리보기는 N번째 줄부터 보여 줍니다. |
| `tsuta-trellis --choose-folder [--owner 창] [--start 폴더] [--recent 폴더]...` | 폴더를 고르는 창을 띄우고, 고른 경로를 표준 출력에 UTF-8로 씁니다. 종료 코드 0은 고름, 1은 취소입니다. |
| `tsuta-trellis --tray` | 창 없이 트레이에서 시작합니다. |
| `tsuta-trellis --last-tabs` | 설정과 상관없이 마지막에 열려 있던 탭으로 시작합니다. `--tray`와 함께 쓰면 트레이에서 기다립니다. |
| `tsuta-trellis --quit` | 켜져 있는 Trellis를 끝냅니다. 종료 코드 0은 남은 것이 없음, 1은 아직 파일 작업 중입니다. |

한 번 켜고 나면 Windows가 이 이름을 기억하므로 실행 창에서 바로 부를 수 있고, 터미널에서는 `start tsuta-trellis`로 부릅니다.

## 모든 것이 내 PC에

Tsuta Trellis에는 네트워크 코드도, 계정도, 추적도 없습니다. 설정 화면의 GitHub 링크는 브라우저에서 열립니다. Trellis가 기억하는 것은 `%APPDATA%\Tsuta Trellis` 폴더에 있습니다.

| 파일 | 내용 |
| --- | --- |
| `settings.json` | 모양, 즐겨찾기, 창 위치, 열린 탭 |
| `tags.json` | 태그와 태그가 붙은 경로 |
| `unfinished.txt` | 복사가 중간에 끊겼을 때 다음 시작에서 치울 임시 파일 |
| `crash.txt` | 비정상 종료 기록 |

## 알아 두면 좋은 점

- PDF 쪽은 Windows에 들어 있는 렌더러로 그립니다. 투명해지는 그러데이션처럼 몇 가지 효과는 빠집니다.
- HWP, HWPX, DOCX, PPTX 쪽은 Trellis가 직접 그립니다. 글꼴과 줄 간격, 복잡한 표가 원래 프로그램과 다를 수 있습니다.
- 스캔한 문서는 글자가 그림으로 들어 있어서 내용 찾기로 찾을 수 없습니다.
- 미리보기는 문서 192 MiB, 시트마다 첫 50,000행, 텍스트 앞부분 256 KB까지 보여 줍니다.
- 다른 프로그램에서 옮긴 파일에는 태그가 따라가지 않습니다.
- 지운 직후에 끝내면 Windows가 최근 폴더 목록을 정리하는 동안 프로세스가 몇 초 더 남아 있을 수 있습니다. 그사이에도 새 창은 바로 열립니다.
- 화면 읽기 프로그램, 네트워크 드라이브와 클라우드 드라이브에 쓰기는 아직 시험하지 않았습니다.

## 직접 빌드하기

Windows 11과 [Rust](https://rustup.rs) 1.98 이상이 필요합니다.

```powershell
git clone https://github.com/Phytoritas/tsuta-trellis
cd tsuta-trellis
cargo run --release
```

`install.ps1`은 빌드해서 내 계정에 설치하고 트레이에서 켭니다.

| 폴더 | 내용 |
| --- | --- |
| `crates/app` | 창과 그리기, 키보드와 마우스, 태그, 설정 |
| `crates/files` | 목록, 정렬, 묶기, 찾기, 크기 계산, 변경 감시, 미리보기, 썸네일 |
| `crates/documents` | 문서를 쪽과 표로 읽기 |
| `crates/actions` | 복사, 이동, 이름 바꾸기, 휴지통, 되돌리기, 클립보드, 끌어다 놓기 |
| `crates/words` | 프로그램에 나오는 모든 영어와 한국어 문구 |
| `installer` | 설치 파일과 무설치판 |
| `site` | 홈페이지 |

파일을 읽고 쓰는 일은 모두 엔진의 스레드에서 하고, 창은 결과만 받아 Direct2D로 그립니다.

의견, 문제 제보, 풀 리퀘스트 모두 환영합니다. 바꾼 것을 시험하는 방법과 언어를 더하는 방법은 [CONTRIBUTING.md](CONTRIBUTING.md)에 있습니다.

## 라이선스

Tsuta Trellis는 [MIT 라이선스](LICENSE)로 자유롭게 쓸 수 있습니다. 함께 쓰인 라이브러리는 저마다의 라이선스를 따르며, 목록은 [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md)에 있습니다.

그림 속 사진은 생성한 것이고 화면 속 파일은 지어낸 것입니다. *Tsuta*(蔦)는 담쟁이를 뜻하는 일본어이고, 컬럼은 담쟁이가 타고 오르는 시렁입니다.
