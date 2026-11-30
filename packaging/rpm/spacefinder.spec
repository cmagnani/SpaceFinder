%global debug_package %{nil}
%define __strip /bin/true

Name:           spacefinder
Version:        0.2.0
Release:        1%{?dist}
Summary:        Fast nested treemap disk space analyzer for Linux
License:        MIT
URL:            https://github.com/cmagnani/SpaceFinder
Requires:       fontconfig
Recommends:     zenity
Recommends:     xdg-utils

%description
SpaceFinder is a lightweight, fast disk space analyzer for Linux inspired by
SpaceMonger 1.4. It features a nested squarified treemap with directory
headers, dark and light themes, color coding by depth/file type/age,
instant search filtering, and FreeDesktop XDG trash integration.

%install
install -Dm755 %{srcroot}/target/release/spacefinder %{buildroot}%{_bindir}/spacefinder
install -Dm644 %{srcroot}/packaging/assets/spacefinder.desktop %{buildroot}%{_datadir}/applications/spacefinder.desktop
install -Dm644 %{srcroot}/packaging/assets/spacefinder.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/spacefinder.svg
install -Dm644 %{srcroot}/LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE

%files
%{_bindir}/spacefinder
%{_datadir}/applications/spacefinder.desktop
%{_datadir}/icons/hicolor/scalable/apps/spacefinder.svg
%license %{_licensedir}/%{name}/LICENSE

%changelog
* Mon Nov 30 2026 SpaceFinder Contributors - 0.2.0-1
- Add multi-language i18n support (FR, EN, DE, ES) with system locale detection

* Fri Nov 27 2026 SpaceFinder Contributors - 0.1.0-1
- Initial release of SpaceFinder
