class Filo < Formula
  desc "The thread between your AI agents - local, automatic engineering context"
  homepage "https://github.com/itsmylife44/filo"
  version "0.1.0"
  license "AGPL-3.0-only"

  on_macos do
    on_arm do
      url "https://github.com/itsmylife44/filo/releases/download/v0.1.0/filo-macos-aarch64.tar.gz"
      sha256 "6c048cdcf5d030fad18506fbd19d2624dd400d76264e12e2f1d135d470305093"
    end
    on_intel do
      url "https://github.com/itsmylife44/filo/releases/download/v0.1.0/filo-macos-x86_64.tar.gz"
      sha256 "edcb60fb97184100c7aa8ce70cd8f3f29f8d4c42cc372b8eb9b174328507335d"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/itsmylife44/filo/releases/download/v0.1.0/filo-linux-x86_64.tar.gz"
      sha256 "d059232fbe67ab545e9e8ed9e2bab2e4f2dc07d4ccaa57904c31c5df95bf2be1"
    end
  end

  def install
    bin.install "filo"
  end

  test do
    assert_match "filo", shell_output("#{bin}/filo --version")
  end
end
