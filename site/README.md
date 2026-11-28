# Kensaku download page

From the repository root, run `python3 -m http.server 8000 --bind 127.0.0.1 --directory site`
and open <http://127.0.0.1:8000/>. The page fetches the latest stable release
from GitHub and caches its version and asset names for six hours in the browser.
The HTML links go to the latest release, so they work with JavaScript disabled
and require no updates when a new version ships.

## Deployment

GitHub Pages is enabled with **GitHub Actions** as the source. Changes under
`site/` or to `.github/workflows/pages.yml` deploy automatically on `master`.

To redeploy manually, open **Actions → Download site → Run workflow** and choose
`master`. After a successful deployment, open <https://yjid.github.io/kensaku/>
while signed out and check that:

- both screenshots and the other site assets load;
- the installer and checksum links resolve;
- disabling JavaScript leaves usable links to GitHub Releases.

The root README links to the page only after these checks pass.
