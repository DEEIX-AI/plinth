# RPM package for Fedora, RHEL 10 and openSUSE Tumbleweed: wraps the binaries already built on the
# release runner, it does not compile. `package.sh` passes `plinth_version` and `plinth_files`.
Name:           plinth
Version:        %{plinth_version}
Release:        1
Summary:        A local-first Markdown writing app
License:        Apache-2.0
URL:            https://github.com/DEEIX-AI/plinth
ExclusiveArch:  x86_64

# Libraries linked at build time (glibc and its symbol versions, libgcc) are found by rpmbuild. The
# window system libraries are loaded at run time and are named here by soname, which Fedora and
# openSUSE both provide under different package names.
Requires:       fontconfig
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libxcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libXrandr.so.2()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libasound.so.2()(64bit)
Recommends:     (dejavu-sans-fonts or dejavu-fonts)

# Ship the release binaries as built: no stripping and no debug package.
%global debug_package %{nil}
# There is no %changelog to take a build date from; the release notes live on github.com/DEEIX-AI/plinth.
%global source_date_epoch_from_changelog 0
%global __os_install_post %{nil}
%global _build_id_links none

%description
A native Rust editor with its own rendering engine, Git integration and terminal.

%install
src=%{plinth_files}
install -Dm755 "$src/plinth" "$src/plinth-pty" -t %{buildroot}%{_bindir}
install -Dm644 "$src/plinth.desktop" "$src/plinth-url-handler.desktop" \
  -t %{buildroot}%{_datadir}/applications
install -Dm644 "$src/plinth.png" %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/plinth.png
install -Dm644 "$src/plinth-open-file.desktop" "$src/plinth-open-folder.desktop" \
  -t %{buildroot}%{_datadir}/kio/servicemenus
install -Dm644 "$src"/plinth-open-*.nemo_action -t %{buildroot}%{_datadir}/nemo/actions
install -Dm644 "$src/LICENSE" "$src/NOTICE" -t %{buildroot}%{_datadir}/licenses/plinth

%files
%{_bindir}/plinth
%{_bindir}/plinth-pty
%{_datadir}/applications/plinth.desktop
%{_datadir}/applications/plinth-url-handler.desktop
%{_datadir}/icons/hicolor/256x256/apps/plinth.png
%{_datadir}/kio/servicemenus/plinth-open-file.desktop
%{_datadir}/kio/servicemenus/plinth-open-folder.desktop
%{_datadir}/nemo/actions/plinth-open-*.nemo_action
%{_datadir}/licenses/plinth
