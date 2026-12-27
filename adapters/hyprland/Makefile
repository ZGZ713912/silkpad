CXX ?= g++
CXXFLAGS := -shared -fPIC -O2 -std=gnu++23 -Wall -Wextra -DWLR_USE_UNSTABLE $(shell pkg-config --cflags hyprland)
TARGET := libsilkpad_hyprland.so

all: $(TARGET)

$(TARGET): src/main.cpp
	$(CXX) $(CXXFLAGS) src/main.cpp -o $(TARGET)

clean:
	rm -f $(TARGET)

.PHONY: all clean
