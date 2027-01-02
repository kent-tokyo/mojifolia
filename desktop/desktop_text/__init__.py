"""Find text in the window of a desktop application and return where it is."""
from .finder import TextFinder
from .types import Element, Frame, Hit, Rect, Result, Status

__all__ = ["TextFinder", "Element", "Frame", "Hit", "Rect", "Result", "Status"]
