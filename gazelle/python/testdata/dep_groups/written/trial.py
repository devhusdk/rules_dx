try:
    import idna
except ImportError:
    idna = None

if __name__ == "__main__":
    print(idna)
